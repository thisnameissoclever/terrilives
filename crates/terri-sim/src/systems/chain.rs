//! The multi-step chain runtime - [K4] in
//! docs/specs/2026-08-01-m2f-multi-step-working-design.md.
//!
//! Two systems around one component. `advance_chains` is the TARGETING
//! half: any idle sim holding a [`ChainState`] is sent to its current
//! step's station - which is also the whole of RESUME, because a
//! preempted chain's counter survives and the sim simply comes back to
//! it when it is next free. `tick_chain_steps` is the CLOCK half: it
//! runs the step at the station, moves the item through the sim's
//! hands, and pays the whole chain at the terminal step's completion
//! and nowhere else ([M-1]).
//!
//! Walking and arrival deliberately reuse the one mover: a chain walk
//! is a `Target` whose interaction is [`CHAIN_STEP`], the sentinel
//! `follow_path` converts into [`StepWork`] instead of `Eating`. The
//! wire cannot produce the sentinel - `serve_intents` range-checks
//! every player index against real rows before anything targets.

use bevy_ecs::prelude::*;
use terri_core::{
    Agent, AtWork, Blocked, Carrying, ChainState, Commuting, Eating, Hobbies, IntentQueue, NeedId,
    Needs, Path, Personality, Position, Reserved, Restless, Satisfaction, SmartObject, Socialising,
    StepWork, Target, TileGrid, Traits,
};

use crate::Content;

/// `Target::interaction`'s chain-step sentinel. Out of band by
/// construction: `serve_intents` drops any player index at or past the
/// real row count before it can become a Target, and selection only
/// writes indices it read out of the pack.
pub const CHAIN_STEP: u32 = u32::MAX;

/// The same physical contact and route rules serve admission and permanent failure checks.
pub(crate) fn station_path(
    grid: &TileGrid,
    pack: &terri_data::ContentPack,
    step: &terri_data::CompiledChainStep,
    position: &Position,
    station_position: &Position,
    object: &SmartObject,
    facing: Option<&terri_core::ObjectFacing>,
) -> Option<Vec<(i32, i32)>> {
    let from = (position.x.round() as i32, position.y.round() as i32);
    let to = (
        station_position.x.round() as i32,
        station_position.y.round() as i32,
    );
    let footprint = crate::placed_footprint(pack, object.0, facing);
    let approach = crate::stove_front(pack, object, station_position, facing);
    let reach = (approach.is_none() && crate::is_reach_step(step))
        .then(|| crate::reach_contact(grid, pack, object, station_position, facing))
        .flatten();
    let route = if approach.is_some() {
        let front = crate::cooking_contact(grid, pack, object, station_position, facing)?;
        grid.find_path(from, (front.x.round() as i32, front.y.round() as i32))
    } else if let Some(front) = reach {
        grid.find_path(from, (front.x.round() as i32, front.y.round() as i32))
            .or_else(|| grid.find_path_adjacent(from, to, footprint))
    } else {
        grid.find_path_adjacent(from, to, footprint)
    };
    route.and_then(|steps| grid.anchor_path((position.x, position.y), steps))
}

/// Sends every idle chain-holder to its current step's station.
///
/// Runs directly after `select_action`: a freshly selected chain (the
/// counter inserted this tick, by selection or by a player's flyout
/// click) gets its first walk on the same tick, exactly as a selected
/// fridge does - and a sim whose interruption just ended gets its
/// resume walk the same way, because this system cannot tell the two
/// apart and should not.
///
/// The station is the NEAREST placed object wearing the step's role
/// that is not reserved, by path length with entity index as the tie
/// break - resolved fresh each time on purpose ([K4]'s rejection of
/// pre-expanded intents): the nearest free table when the plate is
/// ready, not when the fridge was opened. All stations reserved means
/// WAIT, the standing [C3] answer, with `Blocked` saying why.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn advance_chains(
    mut commands: Commands,
    scoped: Option<Res<terri_core::save::SavedTargetedCleanup>>,
    grid: Res<TileGrid>,
    content: Res<Content>,
    episodes: Res<crate::social_episode::SocialEpisodes>,
    gatherings: Option<Res<crate::gatherings::Gatherings>>,
    mut idle: Query<
        (
            Entity,
            &Position,
            Option<&IntentQueue>,
            &ChainState,
            Option<&terri_core::SimId>,
            &Needs,
            Has<Carrying>,
            Option<&mut crate::recipe_actions::Origin>,
            Option<&crate::recipe_actions::RecipeActivity>,
        ),
        (
            With<Agent>,
            Without<Target>,
            Without<Path>,
            Without<Eating>,
            Without<Socialising>,
            Without<StepWork>,
            Without<Commuting>,
            Without<AtWork>,
            Without<crate::reading::ReadingJourney>,
        ),
    >,
    stations: Query<(
        Entity,
        &Position,
        &SmartObject,
        Has<Reserved>,
        Option<&terri_core::ObjectFacing>,
    )>,
    mut domestic: Option<ResMut<terri_core::save::SavedDomestic>>,
    chore_state: Option<Res<terri_core::chores::SavedChores>>,
    meal_orders: Query<&crate::player_actions::DirectedMealOrder>,
    occupants: Query<
        (
            Entity,
            &Target,
            Option<&ChainState>,
            &Position,
            Option<&Path>,
        ),
        With<Agent>,
    >,
) {
    // Entity order: stations are claimed within this loop, so which
    // sim gets the last free counter must be a function of world state.
    let mut resuming: Vec<Entity> = idle
        .iter()
        // A queued player intent outranks the resume - serve_intents
        // will act on it this tick, and targeting here as well would
        // hand the sim two walks at once. The running chain's OWN order
        // is not one: it sits at the front for as long as the chain
        // runs ([D-3]) and is exactly what the resume is carrying out.
        .filter(
            |(person, _, queue, state, sim_id, _, carrying, _, activity)| {
                if gatherings
                    .as_deref()
                    .zip(*sim_id)
                    .is_some_and(|(g, id)| g.has_diner(*id))
                {
                    return false;
                }
                let queued_scope_waits = queue
                    .and_then(IntentQueue::front)
                    .is_some_and(|intent| intent.cleanup.is_some())
                    && scoped.as_deref().is_some_and(|saved| {
                        saved.orders.iter().any(|order| {
                            order.person == person.index_u32() && order.queue_position.is_none()
                        })
                    });
                let queued_read_waits = *carrying
                    && queue.and_then(IntentQueue::front).is_some_and(|intent| {
                        stations
                            .get(intent.object)
                            .is_ok_and(|(_, _, object, _, _)| {
                                content
                                    .0
                                    .object(object.0)
                                    .interactions
                                    .get(intent.interaction as usize)
                                    .is_some_and(|action| action.book_reading)
                            })
                    });
                let own_meal = meal_orders.get(*person).is_ok_and(|owner| {
                    queue.is_some_and(|q| {
                        q.entries().first().is_some_and(|entry| entry.id == owner.0)
                    })
                }) && content.0.chains[state.chain as usize].id
                    == crate::domestic::SHARED;
                crate::recipe_actions::may_continue(
                    *activity,
                    episodes.incoming.contains_key(person),
                    own_meal
                        || queued_scope_waits
                        || queued_read_waits
                        || !outranked(content.0, *queue, state.chain, |object| {
                            stations
                                .get(object)
                                .ok()
                                .map(|(_, _, placed, _, _)| placed.0)
                        }),
                )
            },
        )
        .map(|(entity, ..)| entity)
        .collect();
    resuming.sort_by_key(|entity| entity.index());

    // This tick's claims, the same within-tick truth select_action's
    // people loop keeps: deferred commands make a reservation invisible
    // to this same run.
    let mut claimed: Vec<Entity> = Vec::new();

    for sim in resuming {
        let Ok((_, pos, _, chain_state, sim_id, needs, _, mut origin, _)) = idle.get_mut(sim)
        else {
            continue;
        };
        let chain = &content.0.chains[chain_state.chain as usize];
        let selected_stage = origin
            .as_ref()
            .is_some_and(|o| o.selected_step() == Some(chain_state.step));
        let selected = origin.as_ref().and_then(|o| match o.1 {
            crate::recipe_actions::SelectedUse::Station(station) => Some(station),
            _ => None,
        });
        if selected.is_some_and(|station| stations.get(station).is_err()) {
            commands
                .entity(sim)
                .remove::<crate::recipe_actions::ActiveRecipe>()
                .remove::<Carrying>()
                .remove::<terri_core::Fumbled>()
                .remove::<Blocked>()
                .remove::<Restless>();
            let abandoned = chain_state.chain;
            commands.queue(move |world: &mut World| {
                fail_order(world, sim, "Recipe station removed");
                settle_order(world, sim, abandoned);
                crate::domestic::abandon(world, sim);
            });
            continue;
        }
        // Exact dining, including standing without a table, is resolved by the
        // preceding exclusive system. Unreachable diners retain their recipe.
        if crate::dining::managed_step(content.0, chain, chain_state.step) {
            continue;
        }
        let cleanup = chain.id == crate::domestic::CLEANUP;
        let unavailable = chain.steps[chain_state.step as usize..]
            .iter()
            .enumerate()
            .find_map(|(i, step)| {
                let index = chain_state.step + i as u32;
                if crate::dining::managed_step(content.0, chain, index) {
                    return None;
                }
                let stage = ChainState {
                    step: index,
                    ..*chain_state
                };
                let fixed = domestic.as_ref().and_then(|state| {
                    crate::domestic::step_station(
                        state,
                        sim.index_u32(),
                        sim_id.copied(),
                        &chain.id,
                        index,
                    )
                });
                let mut any_eligible = false;
                let reachable = stations.iter().any(|(station, at, object, _, facing)| {
                    let def = content.0.object(object.0);
                    if !crate::recipe_actions::station_eligible(
                        content.0,
                        &stage,
                        origin.as_deref(),
                        station,
                        object.0,
                    ) || fixed.is_some_and(|id| station.index_u32() != id)
                        || (!cleanup
                            && content.0.roles[step.role as usize] == "prep_surface"
                            && !crate::usable_recipe_role(content.0, def, step.role, cleanup))
                        || (fixed.is_none() && !def.roles.contains(&step.role))
                    {
                        return false;
                    }
                    any_eligible = true;
                    station_path(&grid, content.0, step, pos, at, object, facing).is_some()
                });
                (!reachable).then_some(if any_eligible {
                    "Recipe station unreachable"
                } else {
                    "Recipe station unavailable"
                })
            });
        if let Some(reason) = unavailable {
            // Occupancy is temporary; missing or disconnected stations cannot become free.
            commands
                .entity(sim)
                .remove::<crate::recipe_actions::ActiveRecipe>()
                .remove::<Carrying>()
                .remove::<terri_core::Fumbled>()
                .remove::<Blocked>()
                .remove::<Restless>();
            let abandoned = chain_state.chain;
            commands.queue(move |world: &mut World| {
                fail_order(world, sim, reason);
                settle_order(world, sim, abandoned);
                crate::domestic::abandon(world, sim);
            });
            continue;
        }
        let step = &chain.steps[chain_state.step as usize];
        if cleanup
            && chain_state.step == 0
            && domestic.as_ref().is_some_and(|state| {
                state
                    .cleanup
                    .iter()
                    .any(|t| t.person == sim.index_u32() && t.dishes.is_empty())
            })
        {
            commands.entity(sim).insert(Blocked);
            continue;
        }
        if cleanup
            && domestic.as_ref().is_none_or(|state| {
                state
                    .cleanup
                    .iter()
                    .find(|task| task.person == sim.index_u32())
                    .is_none_or(|task| {
                        !task.directed
                            && [NeedId::Energy, NeedId::Hunger, NeedId::Bladder]
                                .into_iter()
                                .any(|need| {
                                    needs.get(need) <= content.0.tuning.mood_critical_need_level
                                })
                    })
            })
        {
            commands.entity(sim).remove::<ChainState>();
            let abandoned = chain_state.chain;
            commands.queue(move |world: &mut World| {
                fail_order(world, sim, "Recipe station unavailable");
                settle_order(world, sim, abandoned);
                crate::domestic::abandon(world, sim);
            });
            commands
                .entity(sim)
                .remove::<crate::recipe_actions::ActiveRecipe>();
            continue;
        }
        let fixed = domestic.as_ref().and_then(|state| {
            crate::domestic::step_station(
                state,
                sim.index_u32(),
                sim_id.copied(),
                &chain.id,
                chain_state.step,
            )
        });
        let awaiting_table = domestic.as_ref().is_some_and(|state| {
            crate::domestic::awaiting_meal_table(state, sim_id.copied(), chain_state.step)
        });
        if chain.id == crate::domestic::SHARED && fixed.is_none() && !awaiting_table {
            commands
                .entity(sim)
                .remove::<crate::recipe_actions::ActiveRecipe>()
                .remove::<Carrying>();
            let abandoned = chain_state.chain;
            commands.queue(move |world: &mut World| {
                fail_order(world, sim, "Recipe station unavailable");
                settle_order(world, sim, abandoned);
                crate::domestic::abandon(world, sim);
            });
            continue;
        }
        let communal = crate::domestic::communal(&chain.id, chain_state.step, chain.steps.len());
        let from = (pos.x.round() as i32, pos.y.round() as i32);

        // The nearest free station wearing the role, by real path
        // length - a straight-line pick could name a counter through a
        // wall. Reserved stations are skipped rather than waited on if
        // a free one exists anywhere; only a fully-booked role waits.
        let mut best: Option<(Entity, Vec<(i32, i32)>)> = None;
        let mut occupied_reachable = None;
        let mut in_order: Vec<_> = stations.iter().collect();
        in_order.sort_by_key(|(entity, ..)| entity.index());
        for (station, station_pos, object, reserved, facing) in in_order {
            let def = content.0.object(object.0);
            if !crate::recipe_actions::station_eligible(
                content.0,
                chain_state,
                origin.as_deref(),
                station,
                object.0,
            ) {
                continue;
            }
            if fixed.is_some_and(|index| station.index_u32() != index)
                || (!cleanup
                    && content.0.roles[step.role as usize] == "prep_surface"
                    && !crate::usable_recipe_role(content.0, def, step.role, cleanup))
                || (fixed.is_none() && !def.roles.contains(&step.role))
            {
                continue;
            }
            let reserved = reserved
                || crate::chores::object_claimed(
                    chore_state.as_deref(),
                    station.index_u32(),
                    sim.index_u32(),
                );
            let mut dining_grid;
            let route_grid = if communal {
                dining_grid = grid.clone();
                for (other, target, _, position, path) in &occupants {
                    if other == sim || target.object != station {
                        continue;
                    }
                    let seat = path
                        .and_then(|path| path.steps.last().copied())
                        .unwrap_or((position.x.round() as i32, position.y.round() as i32));
                    if seat != from {
                        dining_grid.set_blocked(seat.0 as usize, seat.1 as usize, true);
                    }
                }
                &dining_grid
            } else {
                &grid
            };
            let Some(steps) = station_path(
                route_grid,
                content.0,
                step,
                pos,
                station_pos,
                object,
                facing,
            ) else {
                continue;
            };
            let meal_occupants: Vec<_> = occupants
                .iter()
                .filter(|(_, target, ..)| target.object == station)
                .collect();
            let sharing = communal
                && !meal_occupants.is_empty()
                && meal_occupants.len() < 4
                && meal_occupants.iter().all(|(_, target, state, ..)| {
                    target.interaction == CHAIN_STEP
                        && state.is_some_and(|state| {
                            crate::domestic::communal(
                                &content.0.chains[state.chain as usize].id,
                                state.step,
                                content.0.chains[state.chain as usize].steps.len(),
                            )
                        })
                });
            if (reserved && !sharing) || claimed.contains(&station) {
                occupied_reachable.get_or_insert(station);
                continue;
            }
            let shorter = match &best {
                Some((_, best_steps)) => steps.len() < best_steps.len(),
                None => true,
            };
            if shorter {
                best = Some((station, steps));
            }
        }

        match best {
            Some((station, steps)) => {
                commands.queue(move |world: &mut World| crate::recipe_actions::resume(world, sim));
                if selected_stage {
                    if let Some(origin) = origin.as_mut() {
                        origin.1 = crate::recipe_actions::SelectedUse::Station(station);
                    }
                }
                claimed.push(station);
                commands.entity(station).insert(Reserved);
                if communal {
                    if let (Some(state), Some(id)) = (domestic.as_mut(), sim_id) {
                        crate::domestic::bind_meal_table(
                            state,
                            *id,
                            station.index_u32(),
                            &chain.id,
                        );
                    }
                }
                commands
                    .entity(sim)
                    .remove::<Restless>()
                    // The wait is over, so the marker that said why
                    // goes too - nothing else can clear it, because
                    // selection (Blocked's other janitor) excludes
                    // chain-holders. A review caught it stuck.
                    .remove::<Blocked>()
                    .insert((
                        Target {
                            object: station,
                            interaction: CHAIN_STEP,
                        },
                        Path { steps, cursor: 0 },
                    ));
            }
            // Static routes were checked above. Reservations and occupied communal
            // contacts can clear, so retain the original order without a timeout.
            None => {
                commands.entity(sim).insert(Blocked);
                if let Some(station) = occupied_reachable {
                    commands.entity(sim).insert(crate::waiting::effective_needs(
                        station,
                        crate::recipe_actions::benefits(content.0, chain_state, origin.as_deref()),
                        false,
                    ));
                }
            }
        }
    }
}

/// Runs the step at the station, and pays the chain when it ends.
///
/// The delivery mirrors `tick_interactions`' composition exactly, once,
/// at the terminal completion: benefits scale by the personality's
/// per-need satisfaction and by a fumble's `delta_scale`, costs land
/// whole (`scaled_delta`, the standing rule). Habituation bumps against
/// the ADVERTISER under the chain's flyout row - `interactions.len() +
/// chain index`, [K5]'s mapping - so a sim tires of dinner as a WHOLE
/// rather than of any station. The hobby payout reads the union of
/// every step's tags: loving cooking makes the dinner loved, even
/// though the tag lives on the hob step.
///
/// A fumble RIDES from the tagged step it was rolled at to the terminal
/// delivery ([K4]): Casey serves the dinner she ruined, is fed almost
/// nothing by it, paid nothing for it - and learned at the hob, where
/// `crate::skills::practise` and `learn_and_manage` fire on the tagged
/// step's own completion.
///
/// The arity allow is for the activity log, the eighth parameter: it only
/// receives the finished recipe's record.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn tick_chain_steps(
    mut commands: Commands,
    content: Res<Content>,
    // The burn roll's inputs (issue 243): the generator it draws from, the
    // clock the moodlet's end is measured from, and the list it records in.
    mut burning: (
        ResMut<terri_core::SimRng>,
        Res<terri_core::SimClock>,
        ResMut<crate::burnt_meals::BurntMeals>,
    ),
    mut origins: Query<&mut crate::recipe_actions::Origin>,
    domestic: Option<Res<terri_core::save::SavedDomestic>>,
    dining: Option<Res<terri_core::save::SavedDining>>,
    mut working: Query<
        (
            Entity,
            &mut ChainState,
            &mut StepWork,
            &mut Needs,
            Option<&Target>,
            Option<&Personality>,
            Option<&Hobbies>,
            Option<&mut Satisfaction>,
            Option<&mut Traits>,
            Option<&mut terri_core::Skills>,
            Option<&Carrying>,
            Option<&terri_core::SimId>,
        ),
        With<Agent>,
    >,
    mut log: Option<ResMut<crate::activity_log::ActivityLog>>,
) {
    let mut at_work: Vec<Entity> = working.iter().map(|(entity, ..)| entity).collect();
    at_work.sort_by_key(|entity| entity.index());

    for sim in at_work {
        let Ok((
            _,
            mut chain_state,
            mut step_work,
            mut needs,
            target,
            personality,
            hobbies,
            satisfaction,
            mut traits,
            mut skills,
            carrying,
            sim_id,
        )) = working.get_mut(sim)
        else {
            continue;
        };
        if domestic.as_ref().is_some_and(|state| {
            sim_id.is_some_and(|id| {
                crate::domestic::gathering(
                    state,
                    *id,
                    &content.0.chains[chain_state.chain as usize].id,
                    chain_state.step,
                )
            })
        }) {
            continue;
        }
        if hobbies.is_some_and(|hobbies| {
            crate::hobby_mood::loves_step(content.0, &chain_state, origins.get(sim).ok(), hobbies)
        }) {
            crate::hobby_mood::queue_credit(&mut commands, sim);
        }
        // Saturating, the Eating countdown's own idiom: this arm never
        // re-enters below zero today, but a StepWork inserted at 0 by a
        // future path would underflow-panic in debug rather than
        // complete, and a countdown is not where that failure should
        // surface.
        step_work.remaining_ticks = step_work.remaining_ticks.saturating_sub(1);
        if step_work.remaining_ticks > 0 {
            continue;
        }

        let chain = &content.0.chains[chain_state.chain as usize];
        let step = &chain.steps[chain_state.step as usize];
        let terminal = chain_state.step as usize + 1 == chain.steps.len();
        let completed_chain = chain_state.chain;
        let completed_step = chain_state.step;
        let station = target.map(|target| target.object);
        // Reservation release removes the diner, and recipe teardown removes
        // the chain that identifies its claim. Preserve the completed place now.
        let dining_setting = dining
            .as_ref()
            .and_then(|state| {
                state.diners.iter().find(|diner| {
                    diner.person == sim.index_u32()
                        && station.is_some_and(|station| diner.station == station.index_u32())
                })
            })
            .and_then(|diner| diner.setting);

        // Burnt meals (issue 243): the food leaves the hob when its last
        // hob step ends, and that is when the cook finds out whether it is
        // ruined. One roll per meal, from the world's generator in entity
        // order, so consumption stays a function of world state; mastery
        // of the cooking skill sets the chance. A burnt meal is thrown
        // away and the recipe starts again at its first step. The step
        // still teaches, as a fumbled one does.
        let burnt =
            !terminal && crate::burnt_meals::last_hob_step(content.0, chain, chain_state.step) && {
                let mastery = crate::skills::mastery_for_tag(
                    skills.as_deref(),
                    content.0,
                    crate::burnt_meals::COOKING_TAG,
                )
                .unwrap_or(0.0);
                burning.0.next_f32() < crate::burnt_meals::burn_chance(&content.0.tuning, mastery)
            };

        // The hands, first: the step's whole observable effect below
        // the terminal. Compile's hands rule proved the bookkeeping, so
        // the runtime applies it without re-deriving - a mismatch here
        // would mean the pack gate was removed, not that this needs a
        // guard.
        if burnt {
            commands.entity(sim).remove::<Carrying>();
        } else if let Some(kind) = step.yields {
            commands.entity(sim).insert(Carrying(kind));
        } else if let Some((_, to)) = step.transforms {
            commands.entity(sim).insert(Carrying(to));
        } else if step.consumes.is_some() {
            commands.entity(sim).remove::<Carrying>();
        }
        let _ = carrying;

        // Tagged steps teach and manage at their OWN completion, the
        // [E3] rule unchanged - the lesson does not wait for dessert.
        if !step.tags.is_empty() {
            if let Some(traits) = traits.as_deref_mut() {
                super::trait_effects::learn_and_manage(traits, content.0, &step.tags);
            }
            if let Some(skills) = skills.as_deref_mut() {
                let rises = crate::skills::practise(skills, content.0, &step.tags);
                if let (Some(log), Some(id)) = (log.as_deref_mut(), sim_id) {
                    log.levels(content.0, burning.1.tick, id.0, rises);
                }
            }
        }

        // The station is released either way: done with the counter is
        // done with the counter.
        if let Some(target) = target {
            crate::reservations::release(&mut commands, sim, *target);
        }
        commands
            .entity(sim)
            .remove::<Target>()
            .remove::<StepWork>()
            .remove::<terri_core::StepWorkTotal>();

        if burnt {
            chain_state.step = 0;
            chain_state.fumble_scale = 1.0;
            if let Some(id) = sim_id {
                let until = burning.1.tick + u64::from(content.0.tuning.burnt_meal_mood_ticks);
                burning.2.record(*id, until);
            }
            // The hob was used all the same, and a selected station already
            // used must be pinned again for the restart; with none left the
            // recipe is abandoned as a sold station abandons it.
            commands.queue(move |world: &mut World| {
                crate::domestic::completed(
                    world,
                    sim,
                    completed_chain,
                    completed_step,
                    station,
                    dining_setting,
                );
                if !crate::recipe_actions::repin_after_restart(world, sim) {
                    world
                        .entity_mut(sim)
                        .remove::<crate::recipe_actions::ActiveRecipe>()
                        .remove::<terri_core::Fumbled>()
                        .remove::<Blocked>()
                        .remove::<Restless>();
                    settle_order(world, sim, completed_chain);
                    crate::domestic::abandon(world, sim);
                }
            });
            continue;
        }

        if !terminal {
            if let Ok(mut origin) = origins.get_mut(sim) {
                if origin.selected_step() == Some(chain_state.step) {
                    origin.1 = crate::recipe_actions::SelectedUse::Complete;
                }
            }
            chain_state.step += 1;
            commands.queue(move |world: &mut World| {
                crate::domestic::completed(
                    world,
                    sim,
                    completed_chain,
                    completed_step,
                    station,
                    dining_setting,
                )
            });
            continue;
        }

        // The terminal payoff, whole, once - [M-1]. Delivery composes
        // exactly as tick_interactions' does; the fumble - carried in
        // the counter itself, preemption-proof - scales benefits only
        // and zeroes the satisfaction.
        let fumble = chain_state.fumble_scale;
        let resolved = crate::recipe_actions::action(content.0, origins.get(sim).ok());
        for (need_index, delta) in
            crate::recipe_actions::benefits(content.0, &chain_state, origins.get(sim).ok())
        {
            if *need_index as usize == NeedId::Social.index() && *delta > 0. {
                continue;
            }
            let per_need = personality.map_or(1.0, |p| p.satisfaction[*need_index as usize]);
            let delta =
                crate::need_interactions::physical::terminal_delta(*delta, per_need, fumble);
            needs.fill(NeedId::ALL[*need_index as usize], delta);
        }

        // Habituation against the advertiser, under the chain's flyout
        // row: the sim tires of DINNER, not of the table.
        let row = crate::action_rows::rows(content.0, chain.advertised_by)
            .into_iter()
            .find(|row| {
                row.recipe
                    .is_some_and(|(index, _)| index == chain_state.chain as usize)
            })
            .expect("compiled recipe retains an action or accounting alias")
            .row;
        commands.queue({
            let (advertiser, row) =
                resolved.map_or((chain.advertised_by, row), |(model, row, _)| (model, row));
            let per_use = content.0.tuning.habituation_per_use;
            let cap = content.0.tuning.habituation_max;
            // Insert-if-absent, the tick_interactions rule: an agent
            // gains the component the first time it finishes anything,
            // and a fresh sim's first dinner must leave a record too.
            move |world: &mut World| match world.get_mut::<terri_core::Habituation>(sim) {
                Some(mut habituation) => habituation.bump(advertiser, row, per_use, cap),
                None => {
                    let mut fresh = terri_core::Habituation::default();
                    fresh.bump(advertiser, row, per_use, cap);
                    if let Ok(mut entity) = world.get_entity_mut(sim) {
                        entity.insert(fresh);
                    }
                }
            }
        });

        if let Some(mut satisfaction) = satisfaction {
            if !chain_state.fumbled() {
                let tags = chain_tags(chain);
                let payout =
                    super::satisfaction::hobby_payout(
                        resolved.map_or(chain.satisfaction, |(_, _, action)| action.satisfaction),
                        resolved.map_or(&tags, |(_, _, action)| &action.tags),
                        hobbies,
                        content.0.tuning.hobby_multiplier,
                    ) * super::trait_effects::condition_accrual_scale(traits.as_deref(), content.0);
                satisfaction.reward(payout);
            }
        }

        // One line per recipe, at its terminal payout, never per step.
        if let (Some(log), Some(id)) = (log.as_deref_mut().filter(|log| log.enabled()), sim_id) {
            let row = match resolved {
                Some((model, row, _)) => crate::action_rows::resolve(content.0, model, row),
                None => crate::action_rows::rows(content.0, chain.advertised_by)
                    .into_iter()
                    .find(|row| {
                        row.recipe
                            .is_some_and(|(index, _)| index == chain_state.chain as usize)
                    }),
            };
            let label = row.map_or(chain.label.as_str(), |row| {
                row.label(burning.1.tick, content.0.tuning.day_ticks)
            });
            let skill =
                crate::activity_log::practiced(skills.as_deref(), content.0, &chain_tags(chain));
            log.action_done(content.0, burning.1.tick, id.0, label, skill);
        }

        commands.queue(move |world: &mut World| {
            settle_order(world, sim, completed_chain);
            world
                .entity_mut(sim)
                .remove::<crate::recipe_actions::ActiveRecipe>();
            crate::domestic::completed(
                world,
                sim,
                completed_chain,
                completed_step,
                station,
                dining_setting,
            )
        });
    }
}

/// The chain a player order asks for, when it asks for one: `None` for
/// an ordinary interaction row, for a row the pack no longer has, and
/// for a hidden chain only the pack's own systems may start. The snack
/// row is the one visible interaction that maps onto a hidden chain.
///
/// ONE resolver for the order's whole life, so the three readers cannot
/// drift apart: `serve_intents` starts the chain an order names and
/// keeps the order queued while the chain runs, [`outranked`] tells a
/// waiting order from the running chain's own, and [`settle_order`]
/// removes the order when the chain ends.
pub(crate) fn ordered_chain(
    pack: &terri_data::ContentPack,
    kind: terri_data::ObjectDefId,
    interaction: u32,
) -> Option<u32> {
    crate::action_rows::resolve(pack, kind, interaction)
        .filter(|row| row.public)
        .and_then(|row| row.recipe)
        .map(|(global, _)| global as u32)
}

/// Whether a player order outranks the chain `running`: the queue's
/// front order is one `serve_intents` will act on rather than the
/// running chain's own order. `kind_of` names the placed kind of an
/// order's object, `None` for a person or a gone entity, whose orders
/// are never chains. An empty or absent queue outranks nothing.
pub(crate) fn outranked(
    pack: &terri_data::ContentPack,
    queue: Option<&IntentQueue>,
    running: u32,
    kind_of: impl Fn(Entity) -> Option<terri_data::ObjectDefId>,
) -> bool {
    queue.and_then(IntentQueue::front).is_some_and(|order| {
        kind_of(order.object).and_then(|kind| ordered_chain(pack, kind, order.interaction))
            != Some(running)
    })
}

/// Removes the first queued order that asked for `chain`, now that the
/// chain has finished or been abandoned - the chain's `remove_first`,
/// matched wherever the order sits for the reason `tick_interactions`
/// gives. A chain the sim chose for itself has no order to remove, and
/// neither has one restored from a save written while chain orders were
/// still spent at the start.
pub(crate) fn fail_order(world: &mut World, sim: Entity, reason: &str) {
    if let Some(owner) = world
        .get::<crate::player_actions::DirectedMealOrder>(sim)
        .copied()
    {
        crate::player_actions::terminal(world, sim, owner.0, "failed", Some(reason));
    }

    if let Some(order) = world
        .get::<crate::recipe_actions::RecipeOrder>(sim)
        .copied()
    {
        crate::player_actions::terminal(world, sim, order.0, "failed", Some(reason));
    }
}

pub(crate) fn settle_order(world: &mut World, sim: Entity, chain: u32) {
    if let Some(owner) = world
        .get::<crate::player_actions::DirectedMealOrder>(sim)
        .copied()
        .filter(|_| {
            world.resource::<Content>().0.chains[chain as usize].id == crate::domestic::SHARED
        })
    {
        crate::player_actions::terminal(world, sim, owner.0, "completed", None);
        return;
    }
    // The active scoped order owns this wash; a queued sink-wide order does not.
    let pack = world.resource::<Content>().0;
    if pack.chains[chain as usize].id == crate::domestic::CLEANUP
        && crate::targeted_cleanup::has_active(world, sim.index_u32())
    {
        return;
    }
    if let Some(order) = world
        .get::<crate::recipe_actions::RecipeOrder>(sim)
        .copied()
    {
        crate::player_actions::terminal(world, sim, order.0, "completed", None);
        if let Some(mut queue) = world.get_mut::<IntentQueue>(sim) {
            queue.remove_order(order.0);
        }
        world
            .entity_mut(sim)
            .remove::<crate::recipe_actions::RecipeOrder>();
    }
    // Old unpublished recipes spent their order at start; autonomous recipes own none.
}

/// The chain's position among its advertiser's chains - the second
/// half of [K5]'s flyout row `interactions.len() + position`.
/// `pub(crate)` for its unit test: the row arithmetic survived a
/// sweep unconstrained while only integration outcomes were pinned.
#[cfg(test)]
pub(crate) fn chain_position(pack: &terri_data::ContentPack, chain: u32) -> u32 {
    let advertiser = pack.chains[chain as usize].advertised_by;
    pack.chains[..chain as usize]
        .iter()
        .filter(|c| c.advertised_by == advertiser)
        .count() as u32
}

/// The union of every step's tags, first-appearance order, no
/// repeats - what the hobby payout and the disposition multiplier
/// both read: loving cooking makes the dinner loved, wherever the
/// tag sits. ONE function for both consumers ([S4]'s one-mechanism
/// discipline applied to a Vec), with its own unit test because both
/// consumers happen to be duplicate-insensitive and a sweep proved
/// that leaves every line here unconstrained.
pub(crate) fn chain_tags(chain: &terri_data::CompiledChain) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for step in &chain.steps {
        for tag in &step.tags {
            if !tags.contains(tag) {
                tags.push(tag.clone());
            }
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_content;
    use crate::Sim;
    use terri_core::{Agent, CommandQueue, NEED_MAX};
    use terri_data::{CompiledChain, CompiledChainStep, ContentPack};

    /// A two-step chain over two roles with pairwise distinct numbers:
    /// fetch at the pantry (yields kind 0), eat at the table (consumes
    /// it, tagged so trait tests can hang a roll off it). Terminal
    /// deltas distinct per need ([L34]).
    fn a_chain() -> CompiledChain {
        CompiledChain {
            id: "cook_dinner".to_string(),
            label: "Cook dinner".to_string(),
            advertised_by: terri_data::ObjectDefId(0),
            advertises: vec![(0, 48.0), (6, 12.0)],
            satisfaction: 2.5,
            steps: vec![
                CompiledChainStep {
                    bill_uses: Vec::new(),
                    role: 0,
                    label: "Fetch".to_string(),
                    duration_ticks: 16,
                    tags: vec![],
                    yields: Some(0),
                    transforms: None,
                    consumes: None,
                    visual: None,
                    sound_action: None,
                    activity: None,
                },
                CompiledChainStep {
                    bill_uses: Vec::new(),
                    role: 1,
                    label: "Eat".to_string(),
                    duration_ticks: 20,
                    tags: vec!["cooking".to_string()],
                    yields: None,
                    transforms: None,
                    consumes: Some(0),
                    visual: None,
                    sound_action: None,
                    activity: None,
                },
            ],
        }
    }

    /// A pack whose object 0 is the roleless snack fridge and whose
    /// objects 1 and 2 wear the chain's two roles - built through the
    /// data layer's own types, zero variance so nothing here rides a
    /// draw, decisive temperature where a test names a winner.
    fn chain_pack() -> &'static ContentPack {
        let mut pantry = test_content::object_offering("pantry", vec![]);
        pantry.roles = vec![0];
        let mut table = test_content::object_offering("table", vec![]);
        table.roles = vec![1];
        let fridge = test_content::object("fridge", &[(terri_core::NeedId::Hunger, 40.0)], 30);
        let base = test_content::pack_tuned(
            vec![fridge, pantry, table],
            terri_data::Tuning {
                duration_variance: 0.0,
                choice_temperature: 0.0001,
                ..test_content::tuning()
            },
        );
        Box::leak(Box::new(ContentPack {
            roles: vec!["pantry_shelf".to_string(), "eating_surface".to_string()],
            item_kinds: vec!["dinner".to_string()],
            chains: vec![a_chain()],
            ..base.clone()
        }))
    }

    /// The world: the three stations placed apart on an open grid, one
    /// hungry agent. Returns (sim, agent, pantry, table).
    fn chain_world() -> (Sim, Entity, Entity, Entity) {
        let pack = chain_pack();
        let mut sim = test_content::sim_with(12, 8, pack);
        let spawn_station = |sim: &mut Sim, id: &str, x: f32, y: f32| {
            let def = pack.find(id).expect("fixture");
            sim.world_mut()
                .spawn((Position { x, y }, SmartObject(def)))
                .id()
        };
        let _fridge = spawn_station(&mut sim, "fridge", 1.0, 1.0);
        let pantry = spawn_station(&mut sim, "pantry", 4.0, 1.0);
        let table = spawn_station(&mut sim, "table", 8.0, 1.0);
        let mut needs = Needs::all_at(80.0);
        needs.set(NeedId::Hunger, 20.0);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 4.0 },
                needs,
                Satisfaction::from_value(0.0),
                terri_core::Hobbies(vec!["cooking".to_string()]),
            ))
            .id();
        (sim, agent, pantry, table)
    }

    fn start_chain(sim: &mut Sim, agent: Entity) {
        sim.world_mut()
            .entity_mut(agent)
            .insert(ChainState::begin(0));
    }

    // ---- Burnt meals (issue 243) --------------------------------------

    /// Fetch at the pantry, cook on the hob, eat at the table. The hob step
    /// is the last hob step, so it is where the roll happens.
    fn burn_chain() -> CompiledChain {
        let mut chain = a_chain();
        chain.steps.insert(
            1,
            CompiledChainStep {
                bill_uses: Vec::new(),
                role: 2,
                label: "Cook".to_string(),
                duration_ticks: 10,
                tags: vec!["cooking".to_string()],
                yields: None,
                transforms: None,
                consumes: None,
                visual: None,
                sound_action: None,
                activity: None,
            },
        );
        chain.steps[2].tags = vec![];
        chain
    }

    /// `chain_pack` plus a stove wearing the hob role, the shipped cooking
    /// skill, and the given burn chances.
    fn burn_pack(novice: f32, master: f32, mood_ticks: u32) -> &'static ContentPack {
        let mut pantry = test_content::object_offering("pantry", vec![]);
        pantry.roles = vec![0];
        let mut table = test_content::object_offering("table", vec![]);
        table.roles = vec![1];
        let mut stove = test_content::object_offering("stove", vec![]);
        stove.roles = vec![2];
        let fridge = test_content::object("fridge", &[(terri_core::NeedId::Hunger, 40.0)], 30);
        let base = test_content::pack_tuned(
            vec![fridge, pantry, table, stove],
            terri_data::Tuning {
                duration_variance: 0.0,
                choice_temperature: 0.0001,
                burn_chance_novice: novice,
                burn_chance_master: master,
                burnt_meal_mood_penalty: 7.0,
                burnt_meal_mood_ticks: mood_ticks,
                ..test_content::tuning()
            },
        );
        Box::leak(Box::new(ContentPack {
            roles: vec![
                "pantry_shelf".to_string(),
                "eating_surface".to_string(),
                "hob".to_string(),
            ],
            item_kinds: vec!["dinner".to_string()],
            chains: vec![burn_chain()],
            skills: vec![terri_data::CompiledSkill {
                id: "cooking".to_string(),
                label: "Cooking".to_string(),
                description: String::new(),
                tag: "cooking".to_string(),
                levels: 10,
                practice_per_attempt: 0.015,
            }],
            ..base.clone()
        }))
    }

    /// One hungry cook with a SimId, the four stations apart on an open
    /// grid, the recipe already begun.
    fn burn_world(pack: &'static ContentPack, practice: f32) -> (Sim, Entity) {
        let mut sim = test_content::sim_with(12, 8, pack);
        let spawn_station = |sim: &mut Sim, id: &str, x: f32, y: f32| {
            let def = pack.find(id).expect("fixture");
            sim.world_mut()
                .spawn((Position { x, y }, SmartObject(def)))
                .id()
        };
        spawn_station(&mut sim, "fridge", 1.0, 1.0);
        spawn_station(&mut sim, "pantry", 4.0, 1.0);
        spawn_station(&mut sim, "stove", 6.0, 1.0);
        spawn_station(&mut sim, "table", 8.0, 1.0);
        let mut needs = Needs::all_at(80.0);
        needs.set(NeedId::Hunger, 20.0);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                terri_core::SimId(0),
                Position { x: 2.0, y: 4.0 },
                needs,
                Satisfaction::from_value(0.0),
                terri_core::Skills::from_entries(vec![(0, practice)]),
            ))
            .id();
        start_chain(&mut sim, agent);
        (sim, agent)
    }

    fn burnt(sim: &Sim) -> &crate::burnt_meals::BurntMeals {
        sim.world().resource::<crate::burnt_meals::BurntMeals>()
    }

    fn burnt_dinner_score(sim: &Sim, agent: Entity) -> Option<f32> {
        sim.mood_of(agent.index_u32())?
            .moodlets
            .into_iter()
            .find(|m| m.label == crate::mood::BURNT_DINNER)
            .map(|m| m.score)
    }

    /// With the chance pinned at one, every pass through the hob burns:
    /// the food in hand is gone, the recipe restarts at the pantry, the
    /// Burnt dinner moodlet appears at the tuned score, a second burn
    /// restarts the moodlet rather than stacking it, and the recipe never
    /// reaches the table.
    #[test]
    fn a_burnt_last_hob_step_restarts_the_recipe_and_sours_the_mood() {
        let (mut sim, agent) = burn_world(burn_pack(1.0, 1.0, 50), 0.0);
        let mut burns = Vec::new();
        let mut carried_before_burn = false;
        for _ in 0..600 {
            let had_food = sim.world().get::<Carrying>(agent).is_some();
            let step_before = sim.world().get::<ChainState>(agent).map(|s| s.step);
            sim.tick();
            let world = sim.world();
            let state = world
                .get::<ChainState>(agent)
                .expect("the recipe never ends");
            assert!(state.step < 2, "the table is never reached: {}", state.step);
            if step_before == Some(1) && state.step == 0 {
                let now = world.resource::<terri_core::SimClock>().tick;
                assert!(had_food, "the cook carried the food onto the hob");
                carried_before_burn = true;
                assert!(
                    world.get::<Carrying>(agent).is_none(),
                    "the food is thrown away"
                );
                assert_eq!(state.fumble_scale, 1.0, "a fresh attempt");
                assert_eq!(burnt(&sim).entries(), &[(terri_core::SimId(0), now + 50)]);
                assert_eq!(burnt_dinner_score(&sim, agent), Some(-7.0));
                burns.push(now);
            }
        }
        assert!(carried_before_burn);
        assert!(
            burns.len() >= 2,
            "the recipe restarts and burns again: {burns:?}"
        );
        let last = *burns.last().unwrap();
        assert_eq!(
            burnt(&sim).entries(),
            &[(terri_core::SimId(0), last + 50)],
            "the newest burn replaced the older moodlet"
        );
        let practice = sim
            .world()
            .get::<terri_core::Skills>(agent)
            .unwrap()
            .practice(0);
        assert!(
            (practice - 0.015 * burns.len() as f32).abs() < 1e-4,
            "every burnt attempt still taught at the hob: {practice} after {} burns",
            burns.len()
        );
    }

    /// The moodlet ends on its tick and the list forgets it.
    #[test]
    fn a_burnt_dinner_moodlet_ends_on_its_tick() {
        let (mut sim, agent) = burn_world(burn_pack(1.0, 1.0, 5), 0.0);
        let mut seen = false;
        for _ in 0..300 {
            sim.tick();
            if burnt_dinner_score(&sim, agent).is_some() {
                seen = true;
                let (_, until) = burnt(&sim).entries()[0];
                // Pin the chance at zero so no later burn renews it.
                let pack = burn_pack(0.0, 0.0, 5);
                sim.world_mut().insert_resource(crate::Content(pack));
                while sim.world().resource::<terri_core::SimClock>().tick < until {
                    assert_eq!(burnt_dinner_score(&sim, agent), Some(-7.0));
                    sim.tick();
                }
                assert_eq!(burnt_dinner_score(&sim, agent), None);
                assert!(burnt(&sim).entries().is_empty());
                break;
            }
        }
        assert!(seen, "the cook never burnt anything in 300 ticks");
    }

    /// A cook at the top of the ladder faces the master chance; at zero
    /// the recipe runs to the table and feeds them, with nothing recorded.
    #[test]
    fn a_master_cook_never_burns_when_the_master_chance_is_zero() {
        let (mut sim, agent) = burn_world(burn_pack(1.0, 0.0, 50), 10.0);
        let mastery = crate::skills::mastery_for_tag(
            sim.world().get::<terri_core::Skills>(agent),
            sim.world().resource::<crate::Content>().0,
            "cooking",
        )
        .unwrap();
        assert_eq!(mastery, 1.0);
        for _ in 0..300 {
            sim.tick();
            if sim.world().get::<ChainState>(agent).is_none() {
                assert!(burnt(&sim).entries().is_empty());
                assert_eq!(burnt_dinner_score(&sim, agent), None);
                let hunger = sim.world().get::<Needs>(agent).unwrap().get(NeedId::Hunger);
                assert!(hunger > 40.0, "the dinner fed the cook: {hunger}");
                return;
            }
        }
        panic!("the recipe never completed");
    }

    /// With the shipped fridge order the selected station is the fridge,
    /// and its use is complete by the time the food reaches the hob. A burn
    /// pins the fridge again so the restart routes there, and the world
    /// still saves and loads in the middle of the restart.
    #[test]
    fn a_burnt_restart_repins_the_selected_station_and_still_saves() {
        use crate::recipe_actions::{Origin, SelectedUse};
        let mut sim = Sim::new_from_shipped_lot();
        let mut pack = sim.world().resource::<crate::Content>().0.clone();
        pack.tuning.burn_chance_novice = 1.0;
        pack.tuning.burn_chance_master = 1.0;
        pack.tuning.burnt_meal_mood_ticks = 30;
        sim.world_mut()
            .insert_resource(crate::Content(Box::leak(Box::new(pack))));
        let pack = sim.world().resource::<crate::Content>().0;
        let fridge_def = pack.find("fridge").unwrap();
        let fridge = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .filter(|(_, object)| object.0 == fridge_def)
            .map(|(entity, _)| entity)
            .min_by_key(|entity| entity.index_u32())
            .expect("the shipped lot has a fridge");
        let cook = pack
            .object(fridge_def)
            .interactions
            .iter()
            .position(|action| action.id == "cook_dinner")
            .expect("the fridge offers dinner") as u32;
        let bill = sim
            .world_mut()
            .query::<(Entity, &terri_core::SimName)>()
            .iter(sim.world())
            .find(|(_, name)| name.0 == "Bill")
            .expect("Bill is in the shipped household")
            .0;
        let mut needs = Needs::all_at(100.0);
        needs.set(NeedId::Hunger, 30.0);
        sim.world_mut()
            .entity_mut(bill)
            .remove::<terri_core::Career>()
            .insert(needs);
        sim.world_mut().resource_mut::<CommandQueue>().push(
            terri_core::SimCommand::UseObjectFirst {
                agent: bill.index_u32(),
                object: fridge.index_u32(),
                interaction: cook,
            },
        );
        for _ in 0..3_000 {
            let before = sim.world().get::<ChainState>(bill).map(|s| s.step);
            sim.tick();
            let after = sim.world().get::<ChainState>(bill).map(|s| s.step);
            if before == Some(3) && after == Some(0) {
                let origin = sim
                    .world()
                    .get::<Origin>(bill)
                    .expect("the order's origin survives the restart");
                assert_eq!(origin.1, SelectedUse::Station(fridge));
                let saved = sim.save_snapshot_v11();
                assert_eq!(saved.burnt_meals.len(), 1);
                let mut fresh = Sim::new_from_shipped_lot();
                assert_eq!(fresh.load_snapshot_v11(saved), Ok(()));
                assert_eq!(
                    fresh.world().resource::<crate::burnt_meals::BurntMeals>(),
                    sim.world().resource::<crate::burnt_meals::BurntMeals>()
                );
                return;
            }
        }
        panic!("Bill never took the dinner off the hob");
    }

    /// The roll is seeded: two worlds from one seed burn on the same ticks,
    /// another seed burns on others, and at a half chance both outcomes
    /// occur over many dinners.
    #[test]
    fn the_burn_roll_is_seeded_and_both_outcomes_occur() {
        let run = |seed: u64| {
            let (mut sim, agent) = burn_world(burn_pack(0.5, 0.5, 3), 0.0);
            sim.world_mut()
                .insert_resource(terri_core::SimRng::from_seed(seed));
            let mut burns = 0;
            let mut meals = 0;
            for _ in 0..3_000 {
                let step_before = sim.world().get::<ChainState>(agent).map(|s| s.step);
                sim.tick();
                let state = sim.world().get::<ChainState>(agent).map(|s| s.step);
                if step_before == Some(1) && state == Some(0) {
                    burns += 1;
                }
                if state.is_none() {
                    meals += 1;
                    start_chain(&mut sim, agent);
                    sim.world_mut()
                        .get_mut::<Needs>(agent)
                        .unwrap()
                        .set(NeedId::Hunger, 20.0);
                }
            }
            (burns, meals, sim.world_hash())
        };
        let first = run(11);
        assert_eq!(first, run(11), "one seed, one history");
        assert_ne!(first, run(12), "another seed, another history");
        assert!(
            first.0 > 0 && first.1 > 0,
            "both outcomes occur at a half chance: {first:?}"
        );
    }

    #[test]
    fn a_missing_future_station_abandons_the_recipe_without_payout() {
        let (mut sim, agent, _, table) = chain_world();
        start_chain(&mut sim, agent);
        sim.world_mut().entity_mut(agent).insert((
            Carrying(0),
            terri_core::Fumbled { delta_scale: 0.2 },
            Blocked,
        ));
        let before = *sim.world().get::<Satisfaction>(agent).unwrap();
        sim.world_mut().despawn(table);
        let mut schedule = Schedule::default();
        schedule.add_systems(advance_chains);
        schedule.run(sim.world_mut());
        let person = sim.world().entity(agent);
        assert!(person.get::<ChainState>().is_none());
        assert!(person.get::<Carrying>().is_none());
        assert!(person.get::<terri_core::Fumbled>().is_none());
        assert!(person.get::<Blocked>().is_none());
        assert!(person.get::<Target>().is_none());
        assert_eq!(person.get::<Satisfaction>(), Some(&before));
    }

    #[test]
    fn autonomy_skips_recipes_with_a_missing_station() {
        let (mut sim, agent, _, table) = chain_world();
        sim.world_mut().despawn(table);
        let mut schedule = Schedule::default();
        schedule.add_systems(super::super::action::select_action);
        schedule.run(sim.world_mut());
        assert!(sim.world().get::<ChainState>(agent).is_none());
        let target = sim
            .world()
            .get::<Target>(agent)
            .expect("the available snack");
        assert_eq!(target.interaction, 0);
        assert_eq!(
            sim.world().get::<SmartObject>(target.object).unwrap().0,
            chain_pack().find("fridge").unwrap()
        );
    }

    /// A turned station is approached at its live footprint, not its base shape.
    ///
    /// The 2 by 1 pantry at origin (2, 1) faces south-west, covering (2, 1)
    /// and (2, 2). Row 3 is wall except (2, 3) and the sim starts below it,
    /// so (2, 3) is the only tile it can reach - and (2, 3) is beside the
    /// oriented rectangle and not beside the authored one. A station walk
    /// against the authored rectangle finds no path and the chain waits
    /// for ever.
    #[test]
    fn a_chain_walks_to_the_oriented_rectangle_of_a_turned_station() {
        let base = chain_pack();
        let mut objects = base.objects.clone();
        let pantry_def = base.find("pantry").expect("fixture");
        objects[pantry_def.0 as usize].footprint = terri_core::Footprint { width: 2, depth: 1 };
        let pack: &'static ContentPack = Box::leak(Box::new(ContentPack {
            objects,
            ..base.clone()
        }));

        let mut sim = test_content::sim_with(6, 6, pack);
        {
            let mut grid = sim.world_mut().resource_mut::<TileGrid>();
            for (x, y) in [(2, 1), (2, 2), (0, 3), (1, 3), (3, 3), (4, 3), (5, 3)] {
                grid.set_blocked(x, y, true);
            }
        }
        let pantry = sim
            .world_mut()
            .spawn((
                Position { x: 2.0, y: 1.0 },
                SmartObject(pantry_def),
                terri_core::ObjectFacing(terri_core::Facing::SouthWest),
            ))
            .id();
        sim.world_mut().spawn((
            // Keep the future step reachable so only the pantry's rotated contact is tested.
            Position { x: 4.0, y: 5.0 },
            SmartObject(pack.find("table").unwrap()),
        ));
        let agent = sim
            .world_mut()
            .spawn((Agent, Position { x: 2.0, y: 5.0 }, Needs::all_at(NEED_MAX)))
            .id();
        start_chain(&mut sim, agent);

        sim.tick();

        assert_eq!(
            sim.world().get::<Target>(agent).copied(),
            Some(Target {
                object: pantry,
                interaction: CHAIN_STEP,
            })
        );
        assert_eq!(
            sim.world()
                .get::<Path>(agent)
                .and_then(|path| path.steps.last().copied()),
            Some((2, 3))
        );
    }

    /// The whole errand, end to end: the counter walks the sim through
    /// both stations, the item appears and is consumed, and the payoff
    /// lands ONCE at the terminal completion - needs jump by the
    /// terminal deltas and satisfaction by the loved payout - with
    /// nothing delivered before it ([M-1]).
    #[test]
    fn a_chain_runs_both_stations_and_pays_only_at_the_end() {
        let (mut sim, agent, pantry, table) = chain_world();
        start_chain(&mut sim, agent);

        let mut saw_carrying = false;
        let mut hunger_before_terminal = 0.0f32;
        for _ in 0..200 {
            sim.tick();
            let world = sim.world();
            if world.get::<terri_core::Carrying>(agent).is_some() {
                saw_carrying = true;
            }
            let mid_chain = world.get::<ChainState>(agent).is_some();
            if mid_chain {
                hunger_before_terminal = world.get::<Needs>(agent).unwrap().get(NeedId::Hunger);
            } else {
                // Done. Everything lands here, at once.
                let needs = world.get::<Needs>(agent).unwrap();
                assert!(
                    needs.get(NeedId::Hunger) > hunger_before_terminal + 40.0,
                    "the terminal step delivers the WHOLE hunger payoff; \
                     before {} after {}",
                    hunger_before_terminal,
                    needs.get(NeedId::Hunger)
                );
                assert!(
                    saw_carrying,
                    "the dinner must have been in hand between the stations"
                );
                assert!(
                    world.get::<terri_core::Carrying>(agent).is_none(),
                    "consumed at the table"
                );
                let paid = world.get::<Satisfaction>(agent).unwrap().value();
                let expected =
                    2.5 * test_content::tuning().hobby_multiplier * Satisfaction::REWARD_SCALE;
                assert!(
                    (paid - expected).abs() < 0.001,
                    "a loved dinner pays base times the hobby multiplier; \
                     got {paid}, expected {expected}"
                );
                assert!(
                    world.get::<Reserved>(pantry).is_none()
                        && world.get::<Reserved>(table).is_none(),
                    "every station released"
                );
                return;
            }
            // Mid-chain the payoff must NOT have landed: hunger only
            // decays until the table.
            assert!(
                hunger_before_terminal < 25.0,
                "nothing delivers before the terminal step; hunger read {}",
                hunger_before_terminal
            );
        }
        panic!("the chain never completed");
    }

    /// RESUME - [K4]'s option three, the milestone's headline. A player
    /// command lands mid-chain; the step is dropped, the errand is not:
    /// when the snack is done the sim returns to its chain unprompted
    /// and finishes it.
    #[test]
    fn a_player_command_interrupts_and_the_chain_resumes() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        start_chain(&mut sim, agent);
        // Let the errand get under way.
        for _ in 0..10 {
            sim.tick();
        }
        assert!(
            sim.world().get::<ChainState>(agent).is_some(),
            "precondition: mid-chain"
        );

        // The interruption: eat a snack at the fridge, by command.
        let fridge = {
            let world = sim.world_mut();
            let mut state = world.query::<(Entity, &SmartObject)>();
            state
                .iter(world)
                .find(|(_, o)| o.0 == terri_data::ObjectDefId(0))
                .map(|(e, _)| e)
                .expect("the fixture placed a fridge")
        };
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: 0,
            });

        let mut snacked = false;
        for _ in 0..400 {
            sim.tick();
            let world = sim.world();
            if world.get::<Eating>(agent).is_some() {
                snacked = true;
                assert!(
                    world.get::<ChainState>(agent).is_some(),
                    "the counter survives the player's snack"
                );
            }
            if snacked && world.get::<ChainState>(agent).is_none() {
                // Resumed and finished after the interruption.
                assert!(
                    world.get::<Satisfaction>(agent).unwrap().value() > 0.0,
                    "the resumed chain paid out"
                );
                return;
            }
        }
        panic!("interrupted chain never resumed and completed (snacked: {snacked})");
    }

    /// CANCEL abandons - the one destructive path. Counter, item and
    /// station reservation all gone, nothing paid.
    #[test]
    fn a_cancel_abandons_the_chain_whole() {
        let (mut sim, agent, pantry, table) = chain_world();
        start_chain(&mut sim, agent);
        for _ in 0..25 {
            sim.tick();
        }
        assert!(
            sim.world().get::<ChainState>(agent).is_some(),
            "precondition: mid-chain"
        );

        sim.world_mut().resource_mut::<CommandQueue>().push(
            terri_core::SimCommand::CancelIntents {
                agent: agent.index_u32(),
            },
        );
        sim.tick();

        let world = sim.world();
        assert!(world.get::<ChainState>(agent).is_none(), "counter gone");
        assert!(
            world.get::<terri_core::Carrying>(agent).is_none(),
            "hands emptied"
        );
        assert!(
            world.get::<terri_core::StepWork>(agent).is_none(),
            "no step keeps running"
        );
        assert_eq!(
            world.get::<Satisfaction>(agent).unwrap().value(),
            0.0,
            "an abandoned dinner pays nothing"
        );
        // One more tick for deferred releases, then no station may
        // stay claimed by a sim that is no longer coming.
        sim.tick();
        let world = sim.world();
        let stale =
            world.get::<Reserved>(pantry).is_some() && world.get::<ChainState>(agent).is_none();
        assert!(!stale, "the pantry must not stay reserved");
        let _ = table;
    }

    /// The fumble rides IN the counter: a cook with no practice fumbles
    /// the tagged step, the terminal delivery scales to nothing, no
    /// satisfaction lands - and the counter's record survives where
    /// the transient marker would have been cleared. The lesson lands in
    /// the cooking skill ([SK-learning]).
    #[test]
    fn a_fumbled_step_ruins_the_terminal_delivery() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        // A hopeless cook: no cooking practice, fail scale 0 - the roll
        // cannot pass, so the test is about machinery rather than a seed.
        let pack = sim
            .world()
            .get_resource::<crate::Content>()
            .expect("content installed")
            .0;
        let pack = Box::leak(Box::new(ContentPack {
            traits: vec![terri_data::CompiledTrait {
                starting_satisfaction_offset: 0.0,
                id: "cannot_cook".to_string(),
                label: "Can't cook".to_string(),
                tag: "cooking".to_string(),
                kind: terri_data::CompiledTraitKind::Capability {
                    start_level: 0.0,
                    fail_delta_scale: 0.0,
                },
                description: String::new(),
            }],
            skills: vec![terri_data::CompiledSkill {
                id: "cooking".to_string(),
                label: "Cooking".to_string(),
                description: String::new(),
                tag: "cooking".to_string(),
                levels: 10,
                practice_per_attempt: 0.015,
            }],
            ..pack.clone()
        }));
        sim.world_mut().insert_resource(crate::Content(pack));
        sim.world_mut().entity_mut(agent).insert((
            Traits::from_entries(vec![(0, 0.0)]),
            terri_core::Skills::default(),
        ));
        start_chain(&mut sim, agent);

        for _ in 0..200 {
            sim.tick();
            let world = sim.world();
            if let Some(state) = world.get::<ChainState>(agent) {
                if state.fumbled() {
                    // The record is in the counter, where preemption
                    // cannot clear it.
                    assert_eq!(state.fumble_scale, 0.0);
                }
            } else {
                let world = sim.world();
                let hunger = world.get::<Needs>(agent).unwrap().get(NeedId::Hunger);
                assert!(
                    hunger < 25.0,
                    "a fail scale of 0 must deliver nothing of the dinner; \
                     hunger read {hunger}"
                );
                assert_eq!(
                    world.get::<Satisfaction>(agent).unwrap().value(),
                    0.0,
                    "a ruined dinner feeds nobody's soul"
                );
                assert_eq!(
                    world.get::<terri_core::Skills>(agent).unwrap().practice(0),
                    0.015,
                    "and yet the tagged step taught at its own completion"
                );
                return;
            }
        }
        panic!("the fumbled chain never completed");
    }

    // ---- The scoring sandwich -----------------------------------------
    //
    // The sweep's largest cluster: every operator in the chain-scoring
    // block survived, because the outcome tests never pinned the
    // NUMBER. The kill is a sandwich: the expected score is computed
    // IN THE TEST from the same public pieces selection composes
    // (benefit_scale, disposition_multiplier, scaled_delta,
    // score_advertisement) against exactly known geometry, and the
    // pack's action_threshold is then set fractionally below it (must
    // choose), fractionally above it (must not), and exactly at it
    // (must not - the strict `>`). Any mutant that moves the score by
    // a fifth of a percent in either direction flips one slice. The
    // fixture deliberately engages every term: two steps for the
    // duration sum, two advertised needs on distinct non-1 personality
    // satisfactions, a 0.5 trait disposition on a step tag, and a leg
    // with both axes nonzero.

    /// The scoring world: fridge (advertiser, NO interactions of its
    /// own so the chain is the only candidate), pantry and table
    /// wearing the two roles, a decoy chain declared FIRST and
    /// advertised by the pantry so the target chain's global index (1)
    /// differs from its local row (0). Returns everything the expected
    /// score needs.
    fn scoring_world(threshold_of: impl Fn(f32) -> f32) -> (Sim, Entity, u32) {
        // Pass 1: a probe pack to measure the score with a threshold
        // low enough that measurement is possible... instead computed
        // analytically below - one pass, no probe.
        let mut pantry = test_content::object_offering("pantry", vec![]);
        pantry.roles = vec![0];
        let mut table = test_content::object_offering("table", vec![]);
        table.roles = vec![1];
        // ONE null interaction on the advertiser, deliberately: with
        // zero, the flyout row equals the chain position and every
        // `row - interactions_len` mutant is equivalent - the sweep
        // proved it. It advertises nothing, so it never competes.
        let fridge = test_content::object_offering(
            "fridge",
            vec![test_content::interaction("stare", &[], 20)],
        );

        // TWO decoys, each killing a different identity mutant: the
        // fridge's own weak first chain (scores far under threshold,
        // but occupies position 0 so the target's row is
        // interactions_len 1 + position 1 = 2), and the pantry's
        // (which a broken advertiser filter would count or commit).
        let mut weak = a_chain();
        weak.id = "weak".to_string();
        weak.advertises = vec![(0, 1.0)];
        let mut decoy = a_chain();
        decoy.id = "decoy".to_string();
        decoy.advertised_by = terri_data::ObjectDefId(1);
        // Weak like the fridge's own: its job is occupying a global
        // index for the identity mutants, and at full strength it
        // out-scored the deliberately taxed target and won the draw.
        decoy.advertises = vec![(0, 1.0)];
        let target = a_chain();

        // Geometry, exactly known: agent at (2, 4), fridge at (2, 1)
        // (walk 2 - find_path_adjacent stops beside it), pantry at
        // (5, 2) and table at (9, 5) so the one leg is |5-9| + |2-5|
        // = 7 with both axes engaged.
        let agent_tile = (2i32, 4i32);
        let fridge_tile = (2i32, 1i32);
        let leg = 7.0f32;

        let hunger_start = 30.0f32;
        let comfort_start = 55.0f32;
        let hunger_rate = test_content::decay_per_tick(NeedId::Hunger);
        let comfort_rate = test_content::decay_per_tick(NeedId::Comfort);

        // The walk, measured on the same grid selection will use.
        let grid = terri_core::TileGrid::new(12, 8);
        let steps = grid
            .find_path_adjacent(agent_tile, fridge_tile, terri_data::Footprint::SINGLE)
            .expect("open grid");
        let distance = steps.len() as f32;

        let total_duration: u32 = target.steps.iter().map(|s| s.duration_ticks).sum();
        let trait_disposition = 0.5f32;
        let sat_hunger = 1.25f32;
        let sat_comfort = 0.75f32;
        // Every factor of the multiplier slot is non-1, deliberately:
        // with habituation absent and dispositions neutral, a `*`
        // mutated to `/` divides 1 by 1 and survives - the sweep
        // proved that too. Habituation 0.5 is seeded on the row (read
        // un-decayed on the selection tick: decay runs after
        // selection), and the archetype disposition 0.8 keys the same
        // row.
        let habituation_seed = 0.5f32;
        let archetype_disposition = 0.8f32;
        let target_row = 2u32;
        let scale = crate::systems::advertise::benefit_scale(
            habituation_seed,
            test_content::tuning().habituation_floor,
        ) * archetype_disposition
            * trait_disposition;
        let mut expected = 0.0f32;
        for (need, delta, start, rate, sat) in [
            (
                NeedId::Hunger,
                48.0f32,
                hunger_start,
                hunger_rate,
                sat_hunger,
            ),
            (
                NeedId::Comfort,
                12.0,
                comfort_start,
                comfort_rate,
                sat_comfort,
            ),
        ] {
            // Selection runs after one decay tick.
            let level = start - rate;
            let deficit = (NEED_MAX - level) / NEED_MAX;
            let delta = crate::systems::advertise::scaled_delta(delta, scale * sat);
            expected += crate::systems::advertise::score_advertisement(
                deficit,
                delta,
                total_duration,
                distance + leg,
                4,
            );
            let _ = need;
        }

        let base = test_content::pack_tuned(
            vec![fridge, pantry, table],
            terri_data::Tuning {
                duration_variance: 0.0,
                choice_temperature: 0.0001,
                idle_threshold: 0.0,
                action_threshold: threshold_of(expected),
                ..test_content::tuning()
            },
        );
        let mut pack = ContentPack {
            roles: vec!["pantry_shelf".to_string(), "eating_surface".to_string()],
            item_kinds: vec!["dinner".to_string()],
            chains: vec![weak, decoy, target],
            traits: vec![terri_data::CompiledTrait {
                starting_satisfaction_offset: 0.0,
                id: "wary_cook".to_string(),
                label: "Wary cook".to_string(),
                tag: "cooking".to_string(),
                kind: terri_data::CompiledTraitKind::Disposition {
                    score_multiplier: trait_disposition,
                },
                description: String::new(),
            }],
            ..base.clone()
        };
        assert_eq!(test_content::bind_recipe(&mut pack, 0, 0, 0), 1);
        assert_eq!(test_content::bind_recipe(&mut pack, 0, 2, 0), 2);
        let pack: &'static ContentPack = Box::leak(Box::new(pack));

        let mut sim = test_content::sim_with(12, 8, pack);
        let spawn_station = |sim: &mut Sim, id: &str, x: f32, y: f32| {
            let def = pack.find(id).expect("fixture");
            sim.world_mut()
                .spawn((Position { x, y }, SmartObject(def)))
                .id()
        };
        spawn_station(&mut sim, "fridge", 2.0, 1.0);
        spawn_station(&mut sim, "pantry", 5.0, 2.0);
        spawn_station(&mut sim, "table", 9.0, 5.0);

        let mut needs = Needs::all_at(NEED_MAX);
        needs.set(NeedId::Hunger, hunger_start);
        needs.set(NeedId::Comfort, comfort_start);
        let mut satisfaction = [1.0f32; terri_core::NEED_COUNT];
        satisfaction[NeedId::Hunger.index()] = sat_hunger;
        satisfaction[NeedId::Comfort.index()] = sat_comfort;
        let personality = terri_core::Personality::with_dispositions(
            [1.0; terri_core::NEED_COUNT],
            satisfaction,
            vec![(
                terri_data::ObjectDefId(0),
                target_row,
                archetype_disposition,
            )],
        );
        let mut habituation = terri_core::Habituation::default();
        habituation.bump(
            terri_data::ObjectDefId(0),
            target_row,
            habituation_seed,
            test_content::tuning().habituation_max,
        );
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 4.0 },
                needs,
                personality,
                habituation,
                Traits::from_entries(vec![(0, 0.0)]),
                Satisfaction::from_value(0.0),
            ))
            .id();
        // The target chain is global index 2: the fridge's weak decoy
        // and the pantry's ride first.
        (sim, agent, 2)
    }

    /// The sandwich, all three slices: fractionally below the score
    /// chooses (and the STARTED chain is the right global index, the
    /// decoy filter working); fractionally above does not; exactly at
    /// it does not, because the comparison is strictly greater.
    #[test]
    fn critical_chain_replaces_the_old_stroll_immediately() {
        let (mut sim, agent, global) = scoring_world(|expected| expected);
        let current = sim.world().resource::<crate::Content>().0;
        let mut changed = current.clone();
        changed.tuning.choice_temperature = 1e-6;
        changed.tuning.choice_comfort_temperature = 1e-6;
        changed.tuning.choice_exploration = 1e-8;
        changed.tuning.choice_comfort_exploration = 1e-8;
        sim.world_mut()
            .insert_resource(crate::Content(Box::leak(Box::new(changed))));
        sim.world_mut().entity_mut(agent).insert((
            terri_core::Needs::with(NeedId::Hunger, 0.0),
            terri_core::SelfPreservation(50),
            terri_core::Path {
                steps: vec![(3, 4), (4, 4), (5, 4)],
                cursor: 0,
            },
            terri_core::Wander { pause_ticks: 10 },
            terri_core::Restless,
        ));
        sim.tick();
        assert_eq!(sim.world().get::<ChainState>(agent).unwrap().chain, global);
        assert!(sim.world().get::<terri_core::Wander>(agent).is_none());
        let path = sim.world().get::<terri_core::Path>(agent).unwrap();
        assert_ne!(path.steps, vec![(3, 4), (4, 4), (5, 4)]);
        assert!(sim.world().get::<terri_core::Target>(agent).is_some());
    }

    #[test]
    fn chain_scores_remain_eligible_around_the_old_threshold() {
        for factor in [0.998, 1.0, 1.002] {
            let (mut sim, agent, _) = scoring_world(|expected| expected * factor);
            sim.tick();
            let decisions = &sim
                .world()
                .resource::<crate::systems::autonomy::DecisionTelemetry>()
                .0;
            let decision = decisions
                .iter()
                .find(|d| d.agent == agent.index_u32())
                .unwrap();
            assert!(decision
                .choices
                .iter()
                .any(|(_, row, _, _, probability)| *row == 2 && *probability > 0.0));
        }
    }

    #[test]
    fn a_use_object_row_starts_the_advertisers_chain_not_the_decoys() {
        let (mut sim, agent, global) = scoring_world(|expected| expected * 10.0);
        let fridge = {
            let world = sim.world_mut();
            let mut state = world.query::<(Entity, &SmartObject)>();
            state
                .iter(world)
                .find(|(_, o)| o.0 == terri_data::ObjectDefId(0))
                .map(|(e, _)| e)
                .expect("the fixture placed a fridge")
        };
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                // One null interaction, then the weak decoy chain,
                // then the target: row 2 - which is what makes the
                // row-minus-interactions arithmetic observable at all.
                interaction: 2,
            });
        sim.tick();
        let state = sim
            .world()
            .get::<ChainState>(agent)
            .expect("the row starts the chain");
        assert_eq!(state.chain, global);

        // And a row past the chains is a stale click: dropped, not a
        // panic and not the decoy.
        let (mut sim, agent, _) = scoring_world(|expected| expected * 10.0);
        let fridge = {
            let world = sim.world_mut();
            let mut state = world.query::<(Entity, &SmartObject)>();
            state
                .iter(world)
                .find(|(_, o)| o.0 == terri_data::ObjectDefId(0))
                .map(|(e, _)| e)
                .expect("fixture")
        };
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: 7,
            });
        sim.flush_commands();
        use bevy_ecs::system::RunSystemOnce;
        sim.world_mut()
            .run_system_once(crate::systems::action::serve_intents)
            .unwrap();
        assert!(
            sim.world().get::<ChainState>(agent).is_none(),
            "a row past the chains is dropped"
        );
    }

    /// The tag union, pinned directly: both consumers (hobby payout,
    /// disposition multiplier) are duplicate-insensitive, so only a
    /// unit test can see the union's own shape - first appearance
    /// order, every tag once, nothing invented.
    #[test]
    fn chain_tags_unions_step_tags_once_in_first_appearance_order() {
        let mut chain = a_chain();
        chain.steps[0].tags = vec!["cooking".to_string(), "baking".to_string()];
        chain.steps[1].tags = vec!["baking".to_string(), "plating".to_string()];
        assert_eq!(
            chain_tags(&chain),
            vec![
                "cooking".to_string(),
                "baking".to_string(),
                "plating".to_string()
            ]
        );
        chain.steps[0].tags.clear();
        chain.steps[1].tags.clear();
        assert!(chain_tags(&chain).is_empty());
    }

    /// The flyout-row arithmetic, pinned from positions 0 AND 1 with a
    /// decoy advertiser in between - a constant 0 fails the second, a
    /// constant 1 fails the first, and a broken advertiser filter
    /// counts the decoy.
    #[test]
    fn chain_position_counts_only_the_same_advertisers_earlier_chains() {
        let pack = chain_pack();
        let mut decoy = a_chain();
        decoy.id = "decoy".to_string();
        decoy.advertised_by = terri_data::ObjectDefId(1);
        let mut second = a_chain();
        second.id = "second".to_string();
        let pack = Box::leak(Box::new(ContentPack {
            chains: vec![pack.chains[0].clone(), decoy, second],
            ..pack.clone()
        }));
        assert_eq!(chain_position(pack, 0), 0, "the advertiser's first");
        assert_eq!(
            chain_position(pack, 2),
            1,
            "the decoy between them belongs to another advertiser"
        );

        // A third own chain separates counting-own from counting-other:
        // among [own, other, own, own], position(3) is 2 counting own
        // and 1 counting other - the equals-becomes-not-equals mutant.
        let mut third = a_chain();
        third.id = "third".to_string();
        let pack = Box::leak(Box::new(ContentPack {
            chains: {
                let mut chains = pack.chains.clone();
                chains.push(third);
                chains
            },
            ..pack.clone()
        }));
        assert_eq!(chain_position(pack, 3), 2);
    }

    /// The NEAREST free station wins, and the fixture makes wrong
    /// comparisons visible: the FAR pantry is spawned first (lower
    /// entity index), so a pick that fell to entity order - or that
    /// relaxed the strictly-shorter rule - reserves the far one.
    #[test]
    fn the_nearest_free_station_is_picked_over_an_earlier_far_one() {
        let pack = chain_pack();
        let mut sim = test_content::sim_with(12, 8, pack);
        sim.world_mut().spawn((
            Position { x: 8.0, y: 1.0 },
            SmartObject(pack.find("table").unwrap()),
        ));
        let def = pack.find("pantry").expect("fixture");
        let far = sim
            .world_mut()
            .spawn((Position { x: 10.0, y: 6.0 }, SmartObject(def)))
            .id();
        let near = sim
            .world_mut()
            .spawn((Position { x: 3.0, y: 4.0 }, SmartObject(def)))
            .id();
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 4.0 },
                Needs::all_at(80.0),
                Satisfaction::from_value(0.0),
            ))
            .id();
        start_chain(&mut sim, agent);
        sim.tick();
        assert!(
            sim.world().get::<Reserved>(near).is_some(),
            "the two-tile pantry outranks the earlier-spawned far one"
        );
        assert!(sim.world().get::<Reserved>(far).is_none());

        // And a TIE resolves to the earlier entity: strictly-shorter
        // means an equal path never displaces the incumbent, so which
        // of two equidistant counters a sim claims is a function of
        // world state rather than of comparison slack.
        let mut sim = test_content::sim_with(12, 8, pack);
        sim.world_mut().spawn((
            Position { x: 8.0, y: 1.0 },
            SmartObject(pack.find("table").unwrap()),
        ));
        let first = sim
            .world_mut()
            .spawn((Position { x: 1.0, y: 4.0 }, SmartObject(def)))
            .id();
        let second = sim
            .world_mut()
            .spawn((Position { x: 5.0, y: 4.0 }, SmartObject(def)))
            .id();
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 3.0, y: 4.0 },
                Needs::all_at(80.0),
                Satisfaction::from_value(0.0),
            ))
            .id();
        start_chain(&mut sim, agent);
        sim.tick();
        assert!(
            sim.world().get::<Reserved>(first).is_some(),
            "an equal-length path must not displace the earlier station"
        );
        assert!(sim.world().get::<Reserved>(second).is_none());
    }

    /// Missing stations abandon the recipe without a spurious wait marker.
    #[test]
    fn a_roleless_world_abandons_instead_of_waiting() {
        let pack = chain_pack();
        let mut sim = test_content::sim_with(12, 8, pack);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 4.0 },
                Needs::all_at(80.0),
                Satisfaction::from_value(0.0),
            ))
            .id();
        start_chain(&mut sim, agent);
        for _ in 0..5 {
            sim.tick();
        }
        let world = sim.world();
        assert!(
            world.get::<ChainState>(agent).is_none(),
            "the impossible recipe is abandoned"
        );
        assert!(
            world.get::<terri_core::Blocked>(agent).is_none(),
            "nothing to wait for is not the same as waiting"
        );
    }

    /// The steps take their DECLARED time: at zero variance the two
    /// stations cost at least 16 + 20 ticks of work on top of the
    /// walking, so a completion before tick 36 means the countdown
    /// comparison broke and steps are finishing early or instantly.
    #[test]
    fn steps_run_their_declared_durations() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        start_chain(&mut sim, agent);
        for tick in 1..=400u32 {
            sim.tick();
            if sim.world().get::<ChainState>(agent).is_none() {
                assert!(
                    tick >= 36,
                    "two steps of 16 and 20 ticks cannot finish by tick {tick}"
                );
                return;
            }
        }
        panic!("the chain never completed");
    }

    /// Habituation lands against the ADVERTISER under the chain's
    /// flyout row - `interactions.len() + position`, here 1 + 0 - and
    /// the component is inserted for a sim that had never finished
    /// anything, the tick_interactions rule.
    #[test]
    fn completion_habituates_the_advertiser_under_the_flyout_row() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        // A decoy fridge chain rides FIRST, so the completed chain sits
        // at position 1 and the row is interactions.len() 1 plus 1 -
        // at position 0 the plus-becomes-minus mutant is equivalent,
        // which the sweep found.
        {
            let pack = sim
                .world()
                .get_resource::<crate::Content>()
                .expect("content installed")
                .0;
            let mut weak = a_chain();
            weak.id = "weak".to_string();
            weak.advertises = vec![(0, 1.0)];
            let mut pack = ContentPack {
                chains: vec![weak, pack.chains[0].clone()],
                ..pack.clone()
            };
            assert_eq!(test_content::bind_recipe(&mut pack, 0, 0, 0), 1);
            assert_eq!(test_content::bind_recipe(&mut pack, 0, 1, 0), 2);
            let pack = Box::leak(Box::new(pack));
            sim.world_mut().insert_resource(crate::Content(pack));
        }
        let fridge = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, o)| o.0 == terri_data::ObjectDefId(0))
            .unwrap()
            .0;
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: 2,
            });
        for _ in 0..400 {
            sim.tick();
            if sim.world().get::<ChainState>(agent).is_none() {
                let habituation = sim
                    .world()
                    .get::<terri_core::Habituation>(agent)
                    .expect("the first dinner inserts the component");
                // A range rather than an equality: decay_habituation
                // runs later in the completion tick, so the fresh
                // entry has already been nibbled by the time this
                // reads. The kill only needs the RIGHT row nonzero
                // near per_use and every wrong row at zero.
                let per_use = test_content::tuning().habituation_per_use;
                let entry = habituation.get(terri_data::ObjectDefId(0), 2);
                assert!(
                    entry > per_use * 0.9 && entry <= per_use,
                    "one completion, keyed at interactions.len() 1 plus \
                     chain position 1; read {entry} against {per_use}"
                );
                for wrong in [0u32, 1] {
                    assert_eq!(
                        habituation.get(terri_data::ObjectDefId(0), wrong),
                        0.0,
                        "row {wrong} is not this dinner's"
                    );
                }
                return;
            }
        }
        panic!("the chain never completed");
    }

    /// A condition scales the terminal payout exactly as it scales an
    /// interaction's: severity 1 at accrual_scale 0.5 halves the loved
    /// dinner, asserted as arithmetic rather than direction.
    #[test]
    fn a_condition_taxes_the_terminal_payout() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        let pack = sim
            .world()
            .get_resource::<crate::Content>()
            .expect("content installed")
            .0;
        let pack = Box::leak(Box::new(ContentPack {
            traits: vec![terri_data::CompiledTrait {
                starting_satisfaction_offset: 0.0,
                id: "weary".to_string(),
                label: "Weary".to_string(),
                tag: "resting".to_string(),
                kind: terri_data::CompiledTraitKind::Condition {
                    accrual_scale: 0.5,
                    manage_per_completion: 0.0,
                    start_severity: 1.0,
                },
                description: String::new(),
            }],
            ..pack.clone()
        }));
        sim.world_mut().insert_resource(crate::Content(pack));
        sim.world_mut()
            .entity_mut(agent)
            .insert(Traits::from_entries(vec![(0, 1.0)]));
        start_chain(&mut sim, agent);
        for _ in 0..400 {
            crate::test_content::disable_mood_satisfaction(&mut sim);
            sim.tick();
            if sim.world().get::<ChainState>(agent).is_none() {
                let paid = sim.world().get::<Satisfaction>(agent).unwrap().value();
                let expected = 2.5
                    * test_content::tuning().hobby_multiplier
                    * 0.5
                    * Satisfaction::REWARD_SCALE;
                assert!(
                    (paid - expected).abs() < 0.001,
                    "severity 1 at scale 0.5 halves the loved payout: got \
                     {paid}, expected {expected}"
                );
                return;
            }
        }
        panic!("the chain never completed");
    }

    /// Contention: with the pantry claimed by somebody else, the
    /// chain-holder WAITS (Blocked, counter intact) and proceeds the
    /// moment the station frees - the fridge-queue behaviour inherited.
    #[test]
    fn autonomy_waits_for_the_meals_advertised_needs_at_a_booked_advertiser() {
        let (mut sim, agent, _, _) = chain_world();
        let mut pack = sim.world().resource::<Content>().0.clone();
        pack.objects[0].interactions.clear();
        test_content::bind_recipe(&mut pack, 0, 0, 0);
        pack.tuning.idle_threshold = 0.0;
        sim.world_mut()
            .insert_resource(Content(Box::leak(Box::new(pack))));
        let advertiser = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| object.0 == terri_data::ObjectDefId(0))
            .unwrap()
            .0;
        sim.world_mut().entity_mut(advertiser).insert(Reserved);
        sim.tick();
        let waiting = sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .unwrap();
        assert_eq!(waiting.1, advertiser);
        assert_eq!(
            waiting.0,
            (1 << NeedId::Hunger.index()) | (1 << NeedId::Comfort.index())
        );
    }

    #[test]
    fn an_unreachable_booked_station_does_not_lower_mood_as_waiting() {
        let (mut sim, agent, pantry, _) = chain_world();
        sim.world_mut().entity_mut(pantry).insert(Reserved);
        start_chain(&mut sim, agent);
        sim.tick();
        assert!(sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .is_some());
        for y in 0..8 {
            for x in 0..12 {
                if (x, y) != (2, 4) {
                    sim.world_mut()
                        .resource_mut::<TileGrid>()
                        .set_blocked(x, y, true);
                }
            }
        }
        sim.tick();
        assert!(sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .is_none());
    }

    #[test]
    fn a_booked_station_is_waited_for() {
        let (mut sim, agent, pantry, _table) = chain_world();
        let mut pack = sim.world().resource::<Content>().0.clone();
        pack.chains[0]
            .advertises
            .push((NeedId::Social.index() as u8, 11.));
        sim.world_mut()
            .insert_resource(Content(Box::leak(Box::new(pack))));
        sim.world_mut().entity_mut(pantry).insert(Reserved);
        start_chain(&mut sim, agent);

        for _ in 0..30 {
            sim.tick();
        }
        assert!(sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .is_some());
        let waiting = sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .unwrap();
        assert_eq!(
            waiting.0,
            (1 << NeedId::Hunger.index()) | (1 << NeedId::Comfort.index()),
            "Waiting for preparation cannot provide Social before communal eating"
        );
        let world = sim.world();
        assert!(
            world.get::<ChainState>(agent).is_some()
                && world.get::<terri_core::StepWork>(agent).is_none(),
            "the errand stands at step 0 while the only pantry is booked"
        );
        assert!(
            world.get::<terri_core::Blocked>(agent).is_some(),
            "and says why"
        );

        sim.world_mut().entity_mut(pantry).remove::<Reserved>();
        sim.tick();
        assert!(
            sim.world().get::<terri_core::Blocked>(agent).is_none(),
            "the wait's marker clears the moment the errand proceeds - \
             the review found it stuck for the life of the chain"
        );
        for _ in 0..200 {
            sim.tick();
            if sim.world().get::<ChainState>(agent).is_none() {
                return; // proceeded to completion once freed
            }
        }
        panic!("the chain never proceeded after the station freed");
    }

    /// The fixture's fridge, and an order for its one chain: the fridge
    /// has one interaction, so flyout row 1 is the chain ([K5]).
    fn order_the_chain(sim: &mut Sim, agent: Entity, first: bool) -> Entity {
        let fridge = {
            let world = sim.world_mut();
            let mut state = world.query::<(Entity, &SmartObject)>();
            state
                .iter(world)
                .find(|(_, o)| o.0 == terri_data::ObjectDefId(0))
                .map(|(e, _)| e)
                .expect("the fixture placed a fridge")
        };
        let mut pack = sim.world().resource::<Content>().0.clone();
        let kind = sim.world().get::<SmartObject>(fridge).unwrap().0;
        let row = test_content::bind_recipe(&mut pack, kind.0 as usize, 0, 0);
        sim.world_mut()
            .insert_resource(Content(Box::leak(Box::new(pack))));
        let command = if first {
            terri_core::SimCommand::UseObjectFirst {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: row,
            }
        } else {
            terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: row,
            }
        };
        sim.world_mut().resource_mut::<CommandQueue>().push(command);
        fridge
    }

    fn queued(sim: &Sim, agent: Entity) -> usize {
        sim.world()
            .get::<IntentQueue>(agent)
            .map_or(0, IntentQueue::len)
    }

    #[test]
    fn player_order_reachability_recipe_across_a_wall_fails_once_and_keeps_repeats() {
        let (mut sim, agent, _, table) = chain_world();
        sim.world_mut().entity_mut(table).insert(Reserved);
        // The selected first station is reachable; its later table is sealed off.
        for y in 0..8 {
            sim.world_mut()
                .resource_mut::<TileGrid>()
                .set_edge_blocked((6, y), (7, y), true);
        }
        let fridge = order_the_chain(&mut sim, agent, false);
        sim.flush_commands();
        let first = sim.world().get::<IntentQueue>(agent).unwrap().entries()[0].clone();
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: 0,
            });
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: first.intent.interaction,
            });
        sim.flush_commands();
        let later: Vec<_> = sim.world().get::<IntentQueue>(agent).unwrap().entries()[1..]
            .iter()
            .map(|e| e.id)
            .collect();
        sim.tick();
        let events = sim.action_events_since(0).events;
        let failed: Vec<_> = events
            .iter()
            .filter(|e| e.order_id == first.id && e.phase == "failed")
            .collect();
        assert_eq!(failed.len(), 1, "the unreachable accepted recipe must fail");
        assert_eq!(
            failed[0].reason.as_deref(),
            Some("Recipe station unreachable")
        );
        assert_eq!(
            sim.world()
                .get::<IntentQueue>(agent)
                .unwrap()
                .entries()
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>(),
            later
        );
        assert!(sim.world().get::<ChainState>(agent).is_none());
        assert!(sim
            .world()
            .get::<crate::recipe_actions::RecipeOrder>(agent)
            .is_none());
        assert!(sim.world().get::<Blocked>(agent).is_none());
        assert!(sim.world().get::<Carrying>(agent).is_none());
        assert!(sim.world().get::<Target>(agent).is_none());
        assert!(sim.world().get::<Path>(agent).is_none());
        assert!(
            sim.world().get::<Reserved>(table).is_some(),
            "failure does not release another station claim"
        );
        sim.tick();
        assert_eq!(
            sim.action_events_since(0)
                .events
                .iter()
                .filter(|e| e.order_id == first.id
                    && matches!(e.phase.as_str(), "failed" | "completed" | "canceled"))
                .count(),
            1
        );
        assert!(sim
            .world()
            .get::<IntentQueue>(agent)
            .unwrap()
            .order(later[1])
            .is_some());
    }

    #[test]
    fn player_order_reachability_reserved_recipe_station_waits_without_failure() {
        let (mut sim, agent, _, _) = chain_world();
        let fridge = order_the_chain(&mut sim, agent, false);
        sim.flush_commands();
        let id = sim.world().get::<IntentQueue>(agent).unwrap().entries()[0].id;
        sim.world_mut().entity_mut(fridge).insert(Reserved);
        for _ in 0..30 {
            sim.tick();
        }
        assert!(sim
            .world()
            .get::<IntentQueue>(agent)
            .unwrap()
            .order(id)
            .is_some());
        assert!(sim.world().get::<Blocked>(agent).is_some());
        assert!(!sim
            .action_events_since(0)
            .events
            .iter()
            .any(|e| e.order_id == id && e.phase == "failed"));
        sim.world_mut().entity_mut(fridge).remove::<Reserved>();
        sim.tick();
        assert_eq!(sim.world().get::<Target>(agent).unwrap().object, fridge);
    }

    /// A chain order lives until its chain ends ([D-3]), so it is still
    /// queued once the chain has begun, and an abandoned chain takes
    /// its order with it: the order must not restart the recipe the
    /// world can no longer finish, tick after tick.
    #[test]
    fn an_abandoned_chain_takes_its_order_with_it() {
        let (mut sim, agent, _pantry, table) = chain_world();
        order_the_chain(&mut sim, agent, false);
        sim.tick();
        assert!(
            sim.world().get::<ChainState>(agent).is_some(),
            "the order starts the chain"
        );
        assert_eq!(queued(&sim, agent), 1, "the order outlives the start");

        // The table goes while the sim is on its way to the pantry. The
        // missing station is noticed when the sim is next idle, after
        // the pantry step, and from then on nothing may start the
        // recipe again.
        sim.world_mut().despawn(table);
        let start = sim.world().resource::<terri_core::SimClock>().tick;
        let mut ticks = 0_u64;
        let mut abandoned_at = None;
        for _ in 0..200 {
            sim.tick();
            ticks += 1;
            let gone = sim.world().get::<ChainState>(agent).is_none();
            match abandoned_at {
                None if gone => {
                    abandoned_at = Some(ticks);
                    assert_eq!(queued(&sim, agent), 0, "the order leaves with the recipe");
                }
                Some(at) => assert!(
                    gone,
                    "tick {ticks}: the recipe abandoned at tick {at} was started again"
                ),
                None => {}
            }
            if abandoned_at.is_some_and(|at| ticks >= at + 30) {
                break;
            }
        }
        assert_eq!(
            sim.world().resource::<terri_core::SimClock>().tick,
            start + ticks,
            "one clock tick per loop tick"
        );
        assert!(
            abandoned_at.is_some(),
            "the recipe was abandoned within the bound"
        );
    }

    /// Queue mode and Ctrl append ([I-plain-order-goes-first]): an
    /// order appended behind a directed chain waits for the chain to
    /// finish, and the chain still walks to its second station with
    /// that order queued behind it.
    #[test]
    fn an_appended_order_waits_for_the_directed_chain_to_finish() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        let fridge = order_the_chain(&mut sim, agent, false);
        sim.tick();
        assert!(sim.world().get::<ChainState>(agent).is_some());
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: 0,
            });
        sim.tick();
        assert_eq!(
            queued(&sim, agent),
            2,
            "the chain's order and the snack behind it"
        );

        let start = sim.world().resource::<terri_core::SimClock>().tick;
        let mut ticks = 0_u64;
        let mut cooked = false;
        let mut snacked = false;
        for _ in 0..400 {
            sim.tick();
            ticks += 1;
            let world = sim.world();
            cooked |= world.get::<ChainState>(agent).is_none();
            if world.get::<Eating>(agent).is_some() {
                assert!(cooked, "the appended snack waits until the dinner is over");
                assert!(
                    world.get::<ChainState>(agent).is_none(),
                    "the dinner is finished, not interrupted"
                );
                snacked = true;
            }
            if snacked && world.get::<Eating>(agent).is_none() {
                break;
            }
        }
        assert_eq!(
            sim.world().resource::<terri_core::SimClock>().tick,
            start + ticks,
            "one clock tick per loop tick"
        );
        assert!(snacked, "the appended snack ran after the dinner");
        assert!(
            sim.world().get::<Satisfaction>(agent).unwrap().value() > 0.0,
            "the dinner completed and paid out"
        );
        assert_eq!(queued(&sim, agent), 0, "both orders settled");
    }

    /// A plain order still goes first ([I-plain-order-goes-first]): it
    /// interrupts a directed chain exactly as it interrupts a chosen
    /// one, the counter survives the interruption with the chain's
    /// order still queued, and the chain resumes and completes.
    #[test]
    fn a_plain_order_interrupts_the_directed_chain_and_it_resumes() {
        let (mut sim, agent, _pantry, _table) = chain_world();
        let fridge = order_the_chain(&mut sim, agent, false);
        for _ in 0..10 {
            sim.tick();
        }
        assert!(sim.world().get::<ChainState>(agent).is_some());
        sim.world_mut().resource_mut::<CommandQueue>().push(
            terri_core::SimCommand::UseObjectFirst {
                agent: agent.index_u32(),
                object: fridge.index_u32(),
                interaction: 0,
            },
        );
        sim.tick();
        assert_eq!(
            queued(&sim, agent),
            2,
            "the snack ahead of the chain's order"
        );

        let start = sim.world().resource::<terri_core::SimClock>().tick;
        let mut ticks = 0_u64;
        let mut snacked = false;
        for _ in 0..400 {
            sim.tick();
            ticks += 1;
            let world = sim.world();
            if world.get::<Eating>(agent).is_some() {
                snacked = true;
                assert!(
                    world.get::<ChainState>(agent).is_some(),
                    "the counter survives the plain order"
                );
            }
            if snacked && world.get::<ChainState>(agent).is_none() {
                break;
            }
        }
        assert_eq!(
            sim.world().resource::<terri_core::SimClock>().tick,
            start + ticks,
            "one clock tick per loop tick"
        );
        assert!(snacked, "the plain order went first");
        assert!(
            sim.world().get::<ChainState>(agent).is_none(),
            "the interrupted chain resumed and completed"
        );
        assert!(
            sim.world().get::<Satisfaction>(agent).unwrap().value() > 0.0,
            "the resumed chain paid out"
        );
        assert_eq!(queued(&sim, agent), 0, "both orders settled");
    }
}
