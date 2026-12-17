use super::{dirt_in, keys, policy, work};
use crate::relationship_effects::record_opinion_change as effect;
use bevy_ecs::prelude::*;
use terri_core::{
    chores::*, Agent, AtWork, Career, Commuting, Eating, IntentQueue, Needs, Path, SimClock, SimId,
    Socialising, Target,
};

fn people(world: &World) -> Vec<(u32, Entity)> {
    let Some(mut q) =
        world.try_query_filtered::<(Entity, &SimId), (With<Agent>, Without<terri_core::Visitor>)>()
    else {
        return vec![];
    };
    let mut people: Vec<_> = q
        .iter(world)
        .filter(|(e, _)| world.get::<Needs>(*e).is_some())
        .map(|(e, id)| (id.0, e))
        .collect();
    people.sort_by_key(|p| p.0);
    people
}

fn assignees<'a>(
    world: &World,
    people: &[(u32, Entity)],
    profiles: &'a [ChoreProfile],
) -> Vec<policy::Assignee<'a>> {
    people
        .iter()
        .filter_map(|(id, person)| {
            profiles
                .iter()
                .find(|p| p.sim_id == *id)
                .map(|profile| policy::Assignee {
                    profile,
                    unemployed: world.get::<Career>(*person).is_none(),
                })
        })
        .collect()
}

pub(crate) fn work_needed(world: &World, state: &SavedChores, key: ChoreKey, owner: u32) -> bool {
    let clean = people(world)
        .into_iter()
        .find(|(id, _)| *id == owner)
        .map_or(0.5, |(_, person)| {
            crate::domestic::cleanliness(world, person)
        });
    work_needed_at_cleanliness(world, state, key, clean)
}

pub(crate) fn work_needed_for(
    world: &World,
    state: &SavedChores,
    key: ChoreKey,
    owner: Entity,
) -> bool {
    work_needed_at_cleanliness(
        world,
        state,
        key,
        crate::domestic::cleanliness(world, owner),
    )
}

fn work_needed_at_cleanliness(
    world: &World,
    state: &SavedChores,
    key: ChoreKey,
    clean: f32,
) -> bool {
    match key.kind {
        ChoreKind::Bins => dirt_in(world, state, key) >= 600,
        ChoreKind::Dishes => {
            let units = world
                .get_resource::<terri_core::save::SavedDomestic>()
                .map_or(0, |domestic| {
                    domestic.dishes.iter().map(|dish| dish.units).sum()
                });
            terri_core::cleanliness::dish_response(clean, units) > 0.0
        }
        _ => {
            terri_core::cleanliness::response(clean, dirt_in(world, state, key) as f32 / 1000.0)
                > 0.0
        }
    }
}
pub(crate) fn readiness(world: &World, person: Entity) -> f32 {
    let Some(needs) = world.get::<Needs>(person) else {
        return 0.0;
    };
    let critical = world
        .resource::<crate::Content>()
        .0
        .tuning
        .mood_critical_need_level;
    let urgent = [
        terri_core::NeedId::Energy,
        terri_core::NeedId::Hunger,
        terri_core::NeedId::Bladder,
    ]
    .into_iter()
    .map(|n| needs.get(n))
    .fold(100.0, f32::min);
    ((urgent - critical) / (45.0 - critical)).clamp(0.0, 1.0)
}
fn idle(world: &World, state: &SavedChores, person: Entity) -> bool {
    // A reserved person is waiting for someone walking over to talk or argue.
    // The loader refuses a reserved recipient with work of their own.
    world.get::<terri_core::Reserved>(person).is_none()
        && world
            .get::<crate::reading::ReadingJourney>(person)
            .is_none()
        && world.get::<crate::reading::PendingShift>(person).is_none()
        && !state.tasks.iter().any(|t| t.person == person.index_u32())
        && world.get::<Path>(person).is_none()
        && world.get::<Target>(person).is_none()
        && world.get::<Eating>(person).is_none()
        && world.get::<Socialising>(person).is_none()
        && world.get::<AtWork>(person).is_none()
        && world.get::<Commuting>(person).is_none()
        && world.get::<terri_core::ChainState>(person).is_none()
        && world
            .get::<IntentQueue>(person)
            .is_none_or(|q| q.is_empty())
}
fn cost(world: &World, key: ChoreKey) -> u32 {
    if key.kind.grouped() {
        return super::groups::members(world, key).len() as u32 * 45;
    }
    if key.kind != ChoreKind::Floors {
        return match key.kind {
            ChoreKind::Dishes => 200,
            ChoreKind::Surfaces => 45,
            ChoreKind::Bins => 60,
            _ => 12,
        };
    }
    let grid = world.resource::<terri_core::TileGrid>();
    let rooms = crate::room_regions::RoomRegions::cleanable(world);
    (0..grid.height())
        .flat_map(|y| (0..grid.width()).map(move |x| (x, y)))
        .filter(|(x, y)| {
            grid.is_walkable(*x as i32, *y as i32)
                && rooms.at((*x as i32, *y as i32)) == Some(key.target)
        })
        .count()
        .max(1)
        .div_ceil(9) as u32
        * super::patches::WORK_TICKS
}
/// Refresh completed group eligibility without assigning owners or drawing randomness.
pub(crate) fn refresh_grouped_need(world: &World, state: &mut SavedChores) {
    if !state.board_enabled {
        return;
    }
    let day = world.resource::<SimClock>().tick
        / u64::from(world.resource::<crate::Content>().0.tuning.day_ticks);
    let cleared: Vec<_> = state
        .episodes
        .iter()
        .filter(|e| {
            e.day == day
                && !e.settled
                && e.needed
                && e.key.kind.grouped()
                && !state.tasks.iter().any(|t| t.key == e.key)
                && !work_needed(world, state, e.key, e.owner)
        })
        .map(|e| e.id)
        .collect();
    for episode in &mut state.episodes {
        if cleared.contains(&episode.id) {
            episode.needed = false;
            episode.outcome = DutyOutcome::NoWork;
        }
    }
}

/// The assignments a [`reconcile`] replaced, for [`log_week`].
pub(crate) struct WeekChange {
    pub previous_week: Option<u64>,
    pub previous: Vec<terri_core::chores::ChoreAssignment>,
}

/// Settles the week's assignments and today's episodes. Returns what it
/// replaced when it wrote new assignments, which the caller logs with
/// [`log_week`].
pub(crate) fn reconcile(world: &World, state: &mut SavedChores) -> Option<WeekChange> {
    if !state.board_enabled {
        return None;
    }
    let mut changed = None;
    let day = world.resource::<SimClock>().tick
        / u64::from(world.resource::<crate::Content>().0.tuning.day_ticks);
    let week = day / 7;
    let live = people(world);
    let roster: Vec<_> = live.iter().map(|p| p.0).collect();
    let available = keys(world);
    for episode in &mut state.episodes {
        if !episode.settled && !available.contains(&episode.key) {
            episode.outcome = DutyOutcome::Unavailable;
            episode.unavailable = true;
            episode.settled = true;
        }
    }
    refresh_grouped_need(world, state);
    if state.week != Some(week)
        || state.roster != roster
        || state.assignments.iter().map(|a| a.key).collect::<Vec<_>>() != available
    {
        let candidates = assignees(world, &live, &state.profiles);
        let weighted: Vec<_> = available
            .iter()
            .map(|key| (*key, cost(world, *key)))
            .collect();
        let keep: &[ChoreAssignment] = if state.week == Some(week) && state.roster == roster {
            &state.assignments
        } else {
            &[]
        };
        changed = Some(WeekChange {
            previous_week: state.week,
            previous: state.assignments.clone(),
        });
        let rng = state.rng.as_mut().expect("chore stream is initialized");
        state.assignments = policy::assign(
            &weighted,
            &candidates,
            week,
            policy::DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS,
            rng,
            keep,
        );
        state.week = Some(week);
        state.roster = roster;
    }
    start_episodes(state, day, state.assignments.clone());
    state.episodes.retain(|e| e.day.saturating_add(8) >= day);
    let episodes: std::collections::BTreeSet<_> = state.episodes.iter().map(|e| e.id).collect();
    state.dish_contributions.retain(|r| episodes.contains(&r.0));
    changed
}

/// Logs the week's assignments as one Chores line per owner ([AL-sources]):
/// every owner in a new week, and within a week only the owners whose own
/// duties changed, so a change to the available duties does not repeat
/// everyone's unchanged list.
pub(crate) fn log_week(world: &mut World, state: &SavedChores, change: &WeekChange) {
    let pack = world.resource::<crate::Content>().0;
    let tick = world.resource::<SimClock>().tick;
    let week = state.week.unwrap_or_default();
    let new_week = change.previous_week != state.week;
    let duties = |assignments: &[terri_core::chores::ChoreAssignment], owner: u32| {
        assignments
            .iter()
            .filter(|duty| duty.owner == owner)
            .map(|duty| duty.key)
            .collect::<Vec<_>>()
    };
    let owners: std::collections::BTreeSet<u32> = state
        .assignments
        .iter()
        .map(|duty| duty.owner)
        .filter(|&owner| {
            new_week || duties(&change.previous, owner) != duties(&state.assignments, owner)
        })
        .collect();
    if let Some(mut log) = world.get_resource_mut::<crate::activity_log::ActivityLog>() {
        log.chore_week(pack, tick, week, &state.assignments, &owners);
    }
}

/// Logs one chore outcome, performed by `actor` for `owner` ([AL-sources]).
fn log_outcome(world: &mut World, (actor, owner): (u32, u32), kind: ChoreKind, outcome: i32) {
    let pack = world.resource::<crate::Content>().0;
    let tick = world.resource::<SimClock>().tick;
    if let Some(mut log) = world.get_resource_mut::<crate::activity_log::ActivityLog>() {
        log.chore_outcome(pack, tick, (actor, owner), kind, outcome);
    }
}
/// Construction assigns only new duties; ordinary tick policy owns deferred
/// assignment, week changes, and daily episode maintenance.
pub(super) fn assign_new_duties(world: &World, state: &mut SavedChores, new: &[ChoreKey]) {
    if !state.board_enabled || new.is_empty() {
        return;
    }
    let day = world.resource::<SimClock>().tick
        / u64::from(world.resource::<crate::Content>().0.tuning.day_ticks);
    let candidates = assignees(world, &people(world), &state.profiles);
    let available = keys(world);
    let weighted: Vec<_> = available
        .iter()
        .filter(|key| {
            new.contains(key)
                || state
                    .assignments
                    .iter()
                    .any(|assignment| assignment.key == **key)
        })
        .map(|key| (*key, cost(world, *key)))
        .collect();
    let assignment_week = state.week.unwrap_or(day / 7);
    state.assignments = policy::assign(
        &weighted,
        &candidates,
        assignment_week,
        policy::DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS,
        state.rng.as_mut().expect("chore stream is initialized"),
        &state.assignments,
    );
    if !state.assignments.is_empty() {
        state.week = Some(assignment_week);
    }
    let added = state
        .assignments
        .iter()
        .filter(|assignment| new.contains(&assignment.key))
        .cloned()
        .collect();
    start_episodes(state, day, added);
}

fn start_episodes(state: &mut SavedChores, day: u64, assignments: Vec<ChoreAssignment>) {
    for assignment in assignments {
        if let Some(old) = state
            .episodes
            .iter_mut()
            .rev()
            .find(|e| e.key == assignment.key && e.day == day && !e.settled)
        {
            if old.owner == assignment.owner {
                continue;
            }
            old.outcome = DutyOutcome::Unavailable;
            old.unavailable = true;
            old.settled = true;
        } else if state
            .episodes
            .iter()
            .any(|e| e.key == assignment.key && e.day == day && e.completed_at.is_some())
        {
            continue;
        }
        let id = state.next_episode;
        state.next_episode = state
            .next_episode
            .checked_add(1)
            .expect("chore episode identity exhausted");
        state.episodes.push(ChoreEpisode {
            id,
            key: assignment.key,
            owner: assignment.owner,
            day,
            decision: None,
            outcome: DutyOutcome::Pending,
            performer: None,
            completed_at: None,
            settled: false,
            needed: false,
            unavailable: false,
        });
    }
}

fn history(state: &mut SavedChores, id: u32, outcome: u8) {
    if let Some(p) = state.profiles.iter_mut().find(|p| p.sim_id == id) {
        p.commitment = ((u16::from(p.commitment) * 4 + u16::from(outcome)) / 5) as u8;
    }
}
pub(crate) fn credit(
    world: &mut World,
    state: &mut SavedChores,
    person: u32,
    key: ChoreKey,
    day: u64,
    units: u32,
) {
    if units == 0 {
        return;
    }
    let Some(actor) = crate::dining::entity(world, person)
        .and_then(|e| world.get::<SimId>(e))
        .copied()
    else {
        return;
    };
    let Some(index) = state
        .episodes
        .iter()
        .rposition(|e| e.key == key && e.day == day && !e.settled)
    else {
        return;
    };
    if state.episodes[index].settled {
        return;
    }
    let owner = state.episodes[index].owner;
    let now = world.resource::<SimClock>().tick;
    let today = now / u64::from(world.resource::<crate::Content>().0.tuning.day_ticks);
    let covered = owner != actor.0;
    {
        let e = &mut state.episodes[index];
        e.completed_at = Some(now);
        e.performer = Some(actor.0);
        e.needed = true;
        e.outcome = if covered {
            DutyOutcome::Covered
        } else {
            DutyOutcome::Done
        };
        e.settled = true;
    }
    if !covered {
        history(state, owner, if day == today { 100 } else { 50 });
    } else if state.episodes[index].decision == Some(false)
        && crate::neglect::episode_matured(world, state.episodes[index].id)
    {
        history(state, owner, 50);
    }
    let outcome = if covered {
        crate::activity_log::OUTCOME_COVERED
    } else {
        crate::activity_log::OUTCOME_DONE
    };
    log_outcome(world, (actor.0, owner), key.kind, outcome);
    if covered
        && state.episodes[index].decision == Some(false)
        && crate::neglect::episode_matured(world, state.episodes[index].id)
    {
        if let Some(helper) = crate::dining::entity(world, person) {
            if let Some(affected) = world.get::<SimId>(helper).copied() {
                let delta = crate::relationship_effects::scaled_opinion_delta(
                    world,
                    affected,
                    SimId(owner),
                    crate::relationship_effects::RelationshipCause::ChoreNeglected,
                    -0.004,
                );
                crate::chore_repair::record_annoyance_in(
                    world,
                    state,
                    affected,
                    SimId(owner),
                    key,
                    -delta,
                );
            }
            effect(
                world,
                owner,
                helper,
                -0.004,
                crate::relationship_effects::RelationshipCause::ChoreNeglected,
            );
        }
    }
}
pub(crate) fn tick(world: &mut World, state: &mut SavedChores) {
    if let Some(change) = reconcile(world, state) {
        log_week(world, state, &change);
    }
    crate::neglect::refresh_in(world, state);
    crate::chore_repair::tick_in(world, state);
    if !state.board_enabled {
        return;
    }
    let now = world.resource::<SimClock>().tick;
    let day_ticks = u64::from(world.resource::<crate::Content>().0.tuning.day_ticks);
    let day = now / day_ticks;
    let day_progress = (now % day_ticks) as f32 / day_ticks as f32;
    let live = people(world);
    let mut decision_inputs =
        std::collections::HashMap::<Entity, policy::DailyDecisionInputs>::new();
    for i in 0..state.episodes.len() {
        if state.episodes[i].settled {
            continue;
        }
        let key = state.episodes[i].key;
        let owner = state.episodes[i].owner;
        let person = live.iter().find(|p| p.0 == owner).map(|p| p.1);
        if state.episodes[i].day < day {
            if state
                .tasks
                .iter()
                .any(|t| t.key == key && t.started_day == state.episodes[i].day)
                || (key.kind == ChoreKind::Dishes
                    && state.dish_started.iter().any(|(person, start)| {
                        *start == state.episodes[i].day
                            && world
                                .get_resource::<terri_core::save::SavedDomestic>()
                                .is_some_and(|s| s.cleanup.iter().any(|t| t.person == *person))
                    }))
            {
                continue;
            }
            let needed = work_needed(world, state, key, owner);
            if needed
                && state.episodes[i].needed
                && !state.episodes[i].unavailable
                && person.is_some()
                && !crate::neglect::duty_due(world, state, key, owner)
            {
                continue;
            }
            let missed = needed
                && crate::neglect::duty_due(world, state, key, owner)
                && state.episodes[i].needed
                && !state.episodes[i].unavailable
                && person.is_some();
            state.episodes[i].outcome = if missed {
                DutyOutcome::Missed
            } else if state.episodes[i].needed {
                DutyOutcome::Unavailable
            } else {
                DutyOutcome::NoWork
            };
            state.episodes[i].settled = true;
            if missed {
                decision_inputs.clear();
                history(state, owner, 0);
                log_outcome(
                    world,
                    (owner, owner),
                    key.kind,
                    crate::activity_log::OUTCOME_MISSED,
                );
                for (_, observer) in &live {
                    let cleanliness = crate::domestic::cleanliness(world, *observer);
                    let loss = -(0.008 + 0.012 * cleanliness);
                    if let Some(affected) = world.get::<SimId>(*observer).copied() {
                        let scaled = crate::relationship_effects::scaled_opinion_delta(
                            world,
                            affected,
                            SimId(owner),
                            crate::relationship_effects::RelationshipCause::ChoreNeglected,
                            loss,
                        );
                        crate::chore_repair::record_annoyance_in(
                            world,
                            state,
                            affected,
                            SimId(owner),
                            key,
                            -scaled,
                        );
                    }
                    effect(
                        world,
                        owner,
                        *observer,
                        loss,
                        crate::relationship_effects::RelationshipCause::ChoreNeglected,
                    );
                }
            }
            continue;
        }
        let actionable = work_needed(world, state, key, owner);
        if !actionable && !state.episodes[i].needed {
            state.episodes[i].outcome = DutyOutcome::NoWork;
            continue;
        }
        if !state.episodes[i].needed && state.episodes[i].decision.is_none() {
            state.episodes[i].unavailable = true;
        }
        state.episodes[i].needed = true;
        if state.episodes[i].outcome == DutyOutcome::NoWork {
            state.episodes[i].outcome = match state.episodes[i].decision {
                Some(true) => DutyOutcome::WillDo,
                Some(false) => DutyOutcome::Skipped,
                None => DutyOutcome::Pending,
            };
        }
        let Some(person) = person else {
            state.episodes[i].unavailable = true;
            continue;
        };
        let readiness = readiness(world, person);
        if readiness == 0.0 || !idle(world, state, person) {
            continue;
        }
        if state.episodes[i].decision.is_none() {
            if !actionable {
                continue;
            }
            // Later busy ticks cannot erase this opportunity when settling the day.
            state.episodes[i].unavailable = false;
            let threshold = policy::daily_threshold(
                state.rng.as_ref().expect("chore stream is initialized"),
                &state.episodes[i],
            );
            let profile = state
                .profiles
                .iter()
                .find(|p| p.sim_id == owner)
                .cloned()
                .unwrap_or_else(|| ChoreProfile::neutral(owner));
            let cleanliness = crate::domestic::cleanliness(world, person);
            let willingness_at_mood =
                |mood| policy::willingness(&profile, key.kind, cleanliness, readiness, mood);
            let read_mood =
                || crate::mood::score(world, person.index_u32(), state).unwrap_or(0.0) / 8.0;
            if policy::daily_chance_reaches(
                world,
                person,
                willingness_at_mood,
                read_mood,
                day_progress,
                threshold,
                decision_inputs.entry(person).or_default(),
            ) {
                state.episodes[i].decision = Some(true);
                state.episodes[i].outcome = DutyOutcome::WillDo;
            }
        }
        if state.episodes[i].decision == Some(true) {
            state.episodes[i].unavailable = !work::start(world, state, person, key, false);
            // Starting work can change activity and domestic claims even on failure.
            decision_inputs.clear();
        }
    }
}
