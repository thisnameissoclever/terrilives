//! Persistent neighborhood engine, Tier 2 hourly story ticks, and
//! promote/demote transitions to and from the active household lot (issue #396).

pub mod generator;

use crate::Content;
use bevy_ecs::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use terri_core::character::CharacterPronouns;
use terri_core::neighborhood::{
    NeighborHabitKind, PersonLocation, SavedNeighborCareer, SavedNeighborhood, NEIGHBOR_SIM_ID_BASE,
};
use terri_core::{
    Affinities, Agent, FnvHasher, Habituation, Hobbies, Honesty, NeedId, Needs, Path, Personality,
    Position, Relationships, Reserved, Satisfaction, SelfPreservation, Shyness, SimClock, SimId,
    SimIdAllocator, SimName, Skills, SleepPressure, Socialising, SpriteVariant, Target, Traits,
    Visitor, TICKS_PER_SIM_HOUR,
};

/// Active runtime resource wrapping the persistent neighborhood state.
#[derive(Resource, Clone, Default)]
pub struct Neighborhood {
    pub state: SavedNeighborhood,
}

/// Tracks which pairs of sims have met (primarily household residents vs neighbors).
#[derive(Resource, Clone, Default)]
pub struct MetRegistry {
    pub residents: BTreeMap<SimId, BTreeSet<SimId>>,
}

/// Places off-lot persistent neighbors at their workplace or home according to `minute`.
pub(crate) fn align_locations_for_minute(state: &mut SavedNeighborhood, minute: u16) {
    let workplaces = state.workplaces.clone();
    let lots = state.lots.clone();
    for n in &mut state.neighbors {
        if matches!(n.location, PersonLocation::VisitingLot { .. }) {
            continue;
        }
        if let Some(career) = &n.career {
            if is_working_at_minute(career, minute) {
                let wp_name = workplaces
                    .iter()
                    .find(|w| w.id == career.workplace_id)
                    .map_or("work", |w| w.name.as_str());
                n.location = PersonLocation::AtWork {
                    workplace: career.workplace_id,
                };
                n.last_story_summary = format!("Working a shift at {wp_name}.");
                continue;
            }
        }
        let lot_name = lots
            .iter()
            .find(|l| l.id == n.home_lot)
            .map_or("home", |l| l.name.as_str());
        n.location = PersonLocation::AtHome { lot: n.home_lot };
        n.last_story_summary = format!("At home in {lot_name}.");
    }
}

fn resident_sim_ids(world: &World) -> Vec<u32> {
    let mut ids: Vec<u32> = world
        .try_query_filtered::<&SimId, (With<Agent>, Without<Visitor>)>()
        .map(|mut q| q.iter(world).map(|id| id.0).collect())
        .or_else(|| {
            world
                .try_query_filtered::<&SimId, With<Agent>>()
                .map(|mut q| q.iter(world).map(|id| id.0).collect())
        })
        .unwrap_or_default();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Initializes a fresh deterministic neighborhood from `seed` when none has been
/// initialized yet, seeding resident met records and reciprocal ties.
pub(crate) fn initialize_with_seed(world: &mut World, seed: u64) {
    if world
        .get_resource::<Neighborhood>()
        .is_some_and(|n| n.state.initialized)
    {
        return;
    }
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let current_hour = now / TICKS_PER_SIM_HOUR;
    let minute = minute_of_day(world, now);
    let resident_ids = resident_sim_ids(world);
    let mut state = generator::generate_initial(&resident_ids, pack, seed, current_hour);
    align_locations_for_minute(&mut state, minute);
    let mut met = world
        .get_resource::<MetRegistry>()
        .cloned()
        .unwrap_or_default();
    for (res_id, neighbor_id, _) in &state.resident_relationships {
        met.residents
            .entry(SimId(*res_id))
            .or_default()
            .insert(SimId(*neighbor_id));
    }
    world.insert_resource(met);
    world.insert_resource(Neighborhood { state });
}

/// Ensures an active household has a neighborhood before a player action or
/// promotion uses it. Never replays missed hours from before initialization.
pub(crate) fn ensure_initialized(world: &mut World) {
    let already = world
        .get_resource::<Neighborhood>()
        .is_some_and(|n| n.state.initialized);
    if already {
        let current_hour = world.resource::<SimClock>().tick / TICKS_PER_SIM_HOUR;
        let mut hood = world.resource_mut::<Neighborhood>();
        if hood.state.last_story_hour < current_hour {
            hood.state.last_story_hour = current_hour;
        }
        return;
    }
    let pack = world.resource::<Content>().0;
    let seed = world
        .get_resource::<terri_core::SimRng>()
        .map_or(pack.tuning.rng_seed, terri_core::SimRng::stream_selector);
    initialize_with_seed(world, seed);
}

/// Read-only preview for UI or preflight checks when a household has not
/// initialized its neighborhood yet. Aligns live shift locations without mutating the world.
pub(crate) fn preview_state(world: &World) -> SavedNeighborhood {
    if let Some(n) = world.get_resource::<Neighborhood>() {
        if n.state.initialized {
            return n.state.clone();
        }
    }
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let current_hour = now / TICKS_PER_SIM_HOUR;
    let minute = minute_of_day(world, now);
    let seed = world
        .get_resource::<terri_core::SimRng>()
        .map_or(pack.tuning.rng_seed, terri_core::SimRng::stream_selector);
    let resident_ids = resident_sim_ids(world);
    let mut state = generator::generate_initial(&resident_ids, pack, seed, current_hour);
    align_locations_for_minute(&mut state, minute);
    state
}

/// Living entity index on the active lot for ANY `SimId` (resident or visitor).
pub(crate) fn present_sim_entity(world: &World, sim_id: SimId) -> Option<Entity> {
    let mut query = world.try_query_filtered::<(Entity, &SimId), With<Agent>>()?;
    query
        .iter(world)
        .find(|(_, id)| **id == sim_id)
        .map(|(entity, _)| entity)
}

/// Minutes since midnight (0..1440) for `tick`.
pub(crate) fn minute_of_day(world: &World, tick: u64) -> u16 {
    let day_ticks = u64::from(world.resource::<Content>().0.tuning.day_ticks.max(1));
    let into_day = tick % day_ticks;
    ((into_day * 1440) / day_ticks) as u16
}

/// True when `career` is actively on shift at `minute` (handles overnight wrap).
pub(crate) fn is_working_at_minute(career: &SavedNeighborCareer, minute: u16) -> bool {
    let start = career.shift_start_minute % 1440;
    let end = career.shift_end_minute % 1440;
    if start == end {
        return false;
    }
    if start < end {
        minute >= start && minute < end
    } else {
        minute >= start || minute < end
    }
}

/// True when a career shift overlaps `[window_start, window_end)` in minutes-of-day.
pub(crate) fn shift_overlaps_window(
    career: &SavedNeighborCareer,
    window_start_minute: u16,
    duration_minutes: u16,
) -> bool {
    let step = 30_u16;
    let mut offset = 0_u16;
    while offset < duration_minutes {
        let probe = (window_start_minute + offset) % 1440;
        if is_working_at_minute(career, probe) {
            return true;
        }
        offset += step;
    }
    false
}

/// D3 Tier 2 hourly background simulation.
/// Runs at most once per crossed simulation hour and NEVER replays missed hours on load.
pub(crate) fn tick_story_tier(world: &mut World) {
    let initialized = world
        .get_resource::<Neighborhood>()
        .is_some_and(|n| n.state.initialized);
    if !initialized {
        return;
    }
    let now = world.resource::<SimClock>().tick;
    let current_hour = now / TICKS_PER_SIM_HOUR;
    let minute = minute_of_day(world, now);
    let hour_of_day = minute / 60;

    let mut hood = world.resource_mut::<Neighborhood>();
    if current_hour <= hood.state.last_story_hour {
        return;
    }
    // Single step forward per crossed hour; avoids multi-day replay catch-up spikes.
    hood.state.last_story_hour = current_hour;
    let park_lot = hood
        .state
        .lots
        .iter()
        .find(|l| matches!(l.kind, terri_core::neighborhood::LotKind::Park))
        .map(|l| l.id);
    let workplaces = hood.state.workplaces.clone();
    let lots = hood.state.lots.clone();

    let count = hood.state.neighbors.len();
    for idx in 0..count {
        if matches!(
            hood.state.neighbors[idx].location,
            PersonLocation::VisitingLot { .. }
        ) {
            continue;
        }
        let working = hood.state.neighbors[idx]
            .career
            .as_ref()
            .is_some_and(|c| is_working_at_minute(c, minute));

        if working {
            let wp_id = hood.state.neighbors[idx]
                .career
                .as_ref()
                .map(|c| c.workplace_id)
                .expect("checked career above");
            let wp_name = workplaces
                .iter()
                .find(|w| w.id == wp_id)
                .map_or("work", |w| w.name.as_str());
            let n = &mut hood.state.neighbors[idx];
            n.location = PersonLocation::AtWork { workplace: wp_id };
            n.needs[NeedId::Energy.index()] = (n.needs[NeedId::Energy.index()] - 4.5).max(18.0);
            n.needs[NeedId::Hunger.index()] = (n.needs[NeedId::Hunger.index()] - 3.5).max(20.0);
            n.satisfaction = (n.satisfaction - 0.15).clamp(15.0, 95.0);
            n.last_story_summary = format!("Working a shift at {wp_name}.");
            continue;
        }

        let park_draw = hood.state.rng.range(10);
        let at_park = (14..=18).contains(&hour_of_day) && park_draw < 3;
        if at_park {
            if let Some(park) = park_lot {
                let n = &mut hood.state.neighbors[idx];
                n.location = PersonLocation::AtPark { lot: park };
                n.needs[NeedId::Social.index()] =
                    (n.needs[NeedId::Social.index()] + 4.0).min(100.0);
                n.satisfaction = (n.satisfaction + 0.35).clamp(15.0, 95.0);
                n.last_story_summary = "Stopped by Cedar Park for fresh air.".into();
                continue;
            }
        }

        let home_lot = hood.state.neighbors[idx].home_lot;
        let lot_name = lots
            .iter()
            .find(|l| l.id == home_lot)
            .map_or("home", |l| l.name.as_str());
        let n = &mut hood.state.neighbors[idx];
        n.location = PersonLocation::AtHome { lot: home_lot };
        n.needs[NeedId::Energy.index()] = (n.needs[NeedId::Energy.index()] + 6.0).min(96.0);
        n.needs[NeedId::Hunger.index()] = (n.needs[NeedId::Hunger.index()] + 5.0).min(95.0);
        n.satisfaction = (n.satisfaction + 0.10).clamp(15.0, 95.0);
        n.last_story_summary = format!("Unwinding at {lot_name}.");
    }

    // Light neighbor-to-neighbor relationship drift at occasional hours.
    if count >= 2 && current_hour.is_multiple_of(3) {
        let a_idx = hood.state.rng.range(count);
        let b_idx = (a_idx + 1 + hood.state.rng.range(count - 1)) % count;
        let delta = if hood.state.rng.range(4) == 0 {
            -0.02
        } else {
            0.03
        };
        let a_sim = hood.state.neighbors[a_idx].sim.0;
        let b_sim = hood.state.neighbors[b_idx].sim.0;
        let cur_ab = feeling_in(&hood.state.neighbors[a_idx].relationships, b_sim);
        let cur_ba = feeling_in(&hood.state.neighbors[b_idx].relationships, a_sim);
        generator::set_feeling(
            &mut hood.state.neighbors[a_idx].relationships,
            b_sim,
            cur_ab + delta,
        );
        generator::set_feeling(
            &mut hood.state.neighbors[b_idx].relationships,
            a_sim,
            cur_ba + delta,
        );
        generator::add_met(&mut hood.state.neighbors[a_idx].met_sims, b_sim);
        generator::add_met(&mut hood.state.neighbors[b_idx].met_sims, a_sim);
    }
}

fn feeling_in(entries: &[(u32, f32)], other: u32) -> f32 {
    entries
        .binary_search_by_key(&other, |(id, _)| *id)
        .ok()
        .map_or(0.0, |pos| entries[pos].1)
}

/// Advance the `SimIdAllocator` past the highest neighbor `SimId` when promoting
/// a visitor so snapshot validators (`issued_sim_ids > max(entity.sim_id)`) always hold.
pub(crate) fn reserve_neighbor_id_floor(world: &mut World) {
    let max_neighbor = world
        .get_resource::<Neighborhood>()
        .and_then(|h| h.state.neighbors.iter().map(|n| n.sim.0).max())
        .unwrap_or(NEIGHBOR_SIM_ID_BASE);
    let required = max_neighbor.saturating_add(1);
    let issued = world.resource::<SimIdAllocator>().issued();
    if issued < required {
        world.insert_resource(SimIdAllocator::resumed(required));
    }
}

/// Promotes persistent neighbor `sim_id` to a live visiting `Agent + Visitor`
/// entity entering through the household's front door / street boundary.
/// Enforces strict 1-entity-per-`SimId` deduplication.
pub(crate) fn promote_to_active_lot(world: &mut World, sim_id: SimId) -> Option<Entity> {
    ensure_initialized(world);
    if let Some(existing) = present_sim_entity(world, sim_id) {
        return Some(existing);
    }

    let neighbor = world
        .resource::<Neighborhood>()
        .state
        .neighbors
        .iter()
        .find(|n| n.sim == sim_id)?
        .clone();

    reserve_neighbor_id_floor(world);
    let pack = world.resource::<Content>().0;

    let (spawn_pos, entry_steps) = match crate::household::arrival(world) {
        Ok((pos, steps)) => (pos, steps),
        Err(_) => {
            if let Some((dx, dy)) = crate::lot_frame::front_door(world) {
                (
                    Position {
                        x: dx as f32,
                        y: dy as f32,
                    },
                    Vec::new(),
                )
            } else {
                (Position { x: 4.0, y: 4.0 }, Vec::new())
            }
        }
    };

    let mut needs = Needs::all_at(100.0);
    for need in NeedId::ALL {
        needs.set(need, neighbor.needs[need.index()].clamp(25.0, 100.0));
    }
    // Keep visitors fed/rested enough on arrival that they participate before leaving.
    if needs.get(NeedId::Energy) < 42.0 {
        needs.set(NeedId::Energy, 68.0);
    }
    if needs.get(NeedId::Hunger) < 35.0 {
        needs.set(NeedId::Hunger, 62.0);
    }

    let dispositions = neighbor
        .personality
        .dispositions
        .iter()
        .filter_map(|d| {
            pack.objects
                .iter()
                .position(|o| o.id == d.object)
                .map(|idx| (terri_core::ObjectDefId(idx as u32), d.interaction, d.value))
        })
        .collect();
    let personality = Personality::with_dispositions(
        neighbor.personality.drain,
        neighbor.personality.satisfaction,
        dispositions,
    );

    let traits_vec: Vec<(u32, f32)> = neighbor
        .traits
        .iter()
        .filter_map(|saved| {
            pack.traits
                .iter()
                .position(|def| def.id == saved.id)
                .map(|idx| (idx as u32, saved.state))
        })
        .collect();
    let traits = Traits::from_entries(traits_vec);

    let mut rels = Relationships::default();
    for &(other, feeling) in &neighbor.relationships {
        rels.bump(SimId(other), feeling);
    }

    let variant_count = pack.personalities.len().max(1) as u32;
    let sprite_variant =
        SpriteVariant((sim_id.0.saturating_sub(NEIGHBOR_SIM_ID_BASE)) % variant_count);

    let mut spawned = world.spawn((
        Agent,
        Visitor,
        neighbor.sim,
        SimName(neighbor.name.clone()),
        spawn_pos,
        needs,
        personality,
        traits,
        Hobbies(neighbor.hobbies.clone()),
        Satisfaction::from_value(neighbor.satisfaction),
        rels,
        Habituation::default(),
        Shyness::new(neighbor.shyness).unwrap_or_else(|| Shyness::initial(neighbor.sim)),
        Honesty::new(neighbor.honesty).unwrap_or_else(|| Honesty::initial(neighbor.sim)),
    ));
    spawned.insert((
        SelfPreservation(50),
        sprite_variant,
        neighbor.appearance.clone(),
        CharacterPronouns::default(),
        Affinities::from_values(vec![0.0; pack.affinities.len()]),
        Skills::default(),
        SleepPressure::default(),
    ));
    if !entry_steps.is_empty() {
        spawned.insert(Path {
            steps: entry_steps,
            cursor: 0,
        });
    }
    let entity = spawned.id();

    // Seed resident -> visitor relationships on first promotion if not yet recorded.
    let res_rels = world
        .resource::<Neighborhood>()
        .state
        .resident_relationships
        .clone();
    let residents: Vec<(Entity, SimId)> = world
        .query_filtered::<(Entity, &SimId), (With<Agent>, Without<Visitor>)>()
        .iter(world)
        .map(|(e, id)| (e, *id))
        .collect();
    for (res_entity, res_id) in residents {
        if let Some((_, _, initial_feeling)) = res_rels
            .iter()
            .find(|(r, n, _)| *r == res_id.0 && *n == sim_id.0)
        {
            if *initial_feeling != 0.0 {
                if world.get::<Relationships>(res_entity).is_none() {
                    world
                        .entity_mut(res_entity)
                        .insert(Relationships::default());
                }
                if let Some(mut rel_comp) = world.get_mut::<Relationships>(res_entity) {
                    if rel_comp.feeling(sim_id) == 0.0 {
                        rel_comp.bump(sim_id, *initial_feeling);
                    }
                }
            }
        }
    }

    let active_lot = world.resource::<Neighborhood>().state.active_lot_id;
    let mut hood = world.resource_mut::<Neighborhood>();
    if let Some(entry) = hood.state.neighbors.iter_mut().find(|n| n.sim == sim_id) {
        entry.location = PersonLocation::VisitingLot { lot: active_lot };
        entry.last_story_summary = "Visiting the household.".into();
    }

    Some(entity)
}

/// True when `sim` belongs to the persistent off-lot neighborhood cast.
pub(crate) fn is_neighbor(world: &World, sim: SimId) -> bool {
    world.get_resource::<Neighborhood>().is_some_and(|hood| {
        hood.state.initialized && hood.state.neighbors.iter().any(|n| n.sim == sim)
    })
}

/// Releases any unshared furniture reservation held by `entity`, cancels
/// social episodes and mutual `Socialising`/`Reserved` links on partners,
/// and clears `entity`'s active interaction markers.
pub(crate) fn clear_social_and_target_links(world: &mut World, entity: Entity) {
    crate::social_episode::recipient_departing(world, entity);
    crate::social_episode::interrupt_casual_for_card_game(world, entity);
    let topic_owners: Vec<Entity> = world
        .get_resource::<crate::social_episode::SocialEpisodes>()
        .map_or_else(Vec::new, |episodes| {
            episodes
                .topics
                .keys()
                .copied()
                .filter(|&owner| {
                    owner == entity
                        || world
                            .get::<Socialising>(owner)
                            .is_some_and(|s| s.partner == entity)
                })
                .collect()
        });
    if let Some(mut episodes) = world.get_resource_mut::<crate::social_episode::SocialEpisodes>() {
        episodes
            .rendezvous
            .retain(|&recipient, &mut initiator| recipient != entity && initiator != entity);
        episodes
            .incoming
            .retain(|&k, &mut v| k != entity && v != entity);
        episodes
            .topics
            .retain(|owner, _| !topic_owners.contains(owner));
        episodes.communal.remove(&entity);
        for communal in episodes.communal.values_mut() {
            communal.participants.remove(&entity);
        }
    }

    if let Some(target) = world.get::<Target>(entity).copied() {
        let shared = world
            .query_filtered::<(Entity, &Target), With<Agent>>()
            .iter(world)
            .any(|(other, t)| other != entity && t.object == target.object);
        if !shared && world.get_entity(target.object).is_ok() {
            world.entity_mut(target.object).remove::<Reserved>();
        }
    }

    if let Some(soc) = world.get::<Socialising>(entity).copied() {
        if world.get_entity(soc.partner).is_ok() {
            world.entity_mut(soc.partner).remove::<Socialising>();
            world.entity_mut(soc.partner).remove::<Reserved>();
        }
    }
    let others_with_partner: Vec<Entity> = world
        .query_filtered::<(Entity, &Socialising), With<Agent>>()
        .iter(world)
        .filter(|(e, s)| *e != entity && s.partner == entity)
        .map(|(e, _)| e)
        .collect();
    for other in others_with_partner {
        world.entity_mut(other).remove::<Socialising>();
        world.entity_mut(other).remove::<Reserved>();
    }

    if let Ok(mut em) = world.get_entity_mut(entity) {
        em.remove::<Target>();
        em.remove::<Socialising>();
        em.remove::<Reserved>();
    }
}

/// Demotes an on-lot visitor back to Tier 2 story state, cleanly leaving card
/// games and releasing active social/target reservations while preserving distrust.
pub(crate) fn demote_to_story_tier(world: &mut World, sim_id: SimId) {
    let Some(entity) = present_sim_entity(world, sim_id) else {
        return;
    };
    if world.get::<Visitor>(entity).is_none() {
        return;
    }

    // Snapshot updated feelings, satisfaction, needs, and honesty BEFORE teardown.
    let updated_needs = world.get::<Needs>(entity).map(|n| *n.as_slice());
    let updated_sat = world.get::<Satisfaction>(entity).map(|s| s.value());
    let updated_rels: Vec<(u32, f32)> = world
        .get::<Relationships>(entity)
        .map(|r| {
            r.entries()
                .iter()
                .map(|(id, feeling)| (id.0, *feeling))
                .collect()
        })
        .unwrap_or_default();
    let updated_honesty = world.get::<Honesty>(entity).map(|h| h.value());
    let updated_shyness = world.get::<Shyness>(entity).map(|s| s.value());

    let res_feelings: Vec<(u32, f32)> = world
        .query_filtered::<(&SimId, Option<&Relationships>), (With<Agent>, Without<Visitor>)>()
        .iter(world)
        .map(|(id, rel)| (id.0, rel.map_or(0.0, |r| r.feeling(sim_id))))
        .collect();

    // Leave any active card-game session cleanly WITHOUT stripping SavedCheatDistrust.
    crate::card_games::leave_session(world, entity);
    if world.get::<crate::pool::PoolEpisode>(entity).is_some() {
        crate::player_actions::cancel_all(world, entity, "Visitor left");
    }
    crate::social_conflicts::remove_actor(world, entity);
    crate::social_episode::depart_person(world, entity);
    crate::attendance::forget(world, sim_id);
    if let Some(mut beds) = world.get_resource_mut::<crate::beds::BedAssignments>() {
        beds.set(sim_id, None);
    }
    if let Some(mut burnt) = world.get_resource_mut::<crate::burnt_meals::BurntMeals>() {
        burnt.forget(sim_id);
    }
    if let Some(mut fights) = world.get_resource_mut::<crate::fights::Fights>() {
        fights.forget(sim_id);
    }
    if let Some(mut fade) = world.get_resource_mut::<crate::presence_fade::PresenceFade>() {
        fade.forget(sim_id);
    }
    if let Some(mut memory) = world.get_resource_mut::<crate::topic_memory::TopicMemory>() {
        memory.forget(sim_id);
    }
    if let Some(mut illnesses) = world.get_resource_mut::<crate::illness::Illnesses>() {
        illnesses.forget(sim_id);
    }
    crate::company_mood::forget_person(world, sim_id);
    crate::domestic::remove_person(world, entity);

    let own_target = world.get::<Target>(entity).copied();
    let partner = world.get::<Socialising>(entity).map(|talk| Target {
        object: talk.partner,
        interaction: talk.interaction,
    });
    if let Some(target) = own_target {
        crate::reservations::release_now(world, entity, target);
    }
    if let Some(target) = partner {
        crate::reservations::release_now(world, entity, target);
    }
    clear_social_and_target_links(world, entity);

    let mut living_entities: Vec<_> = world.query::<Entity>().iter(world).collect();
    living_entities.sort_unstable_by_key(|e| e.index_u32());
    for other in living_entities {
        if other == entity {
            continue;
        }
        if world
            .get::<Target>(other)
            .is_some_and(|t| t.object == entity)
        {
            crate::mortality::clear_action(world, other);
        } else if world
            .get::<Socialising>(other)
            .is_some_and(|s| s.partner == entity)
        {
            world
                .entity_mut(other)
                .remove::<(Socialising, terri_core::ConversationVoice, Reserved)>();
        }
        if let Some(mut queue) = world.get_mut::<terri_core::IntentQueue>(other) {
            queue.retain(|order| order.intent.object != entity);
        }
    }

    let minute = minute_of_day(world, world.resource::<SimClock>().tick);
    if let Some(mut hood) = world.get_resource_mut::<Neighborhood>() {
        for (res_id, feeling) in res_feelings {
            match hood
                .state
                .resident_relationships
                .binary_search_by_key(&(res_id, sim_id.0), |(r, n, _)| (*r, *n))
            {
                Ok(pos) => {
                    if feeling == 0.0 {
                        hood.state.resident_relationships.remove(pos);
                    } else {
                        hood.state.resident_relationships[pos].2 = feeling;
                    }
                }
                Err(pos) => {
                    if feeling != 0.0 {
                        hood.state
                            .resident_relationships
                            .insert(pos, (res_id, sim_id.0, feeling));
                    }
                }
            }
        }
        let lot_names: Vec<_> = hood
            .state
            .lots
            .iter()
            .map(|l| (l.id, l.name.clone()))
            .collect();
        if let Some(entry) = hood.state.neighbors.iter_mut().find(|n| n.sim == sim_id) {
            if let Some(needs) = updated_needs {
                entry.needs = needs;
            }
            if let Some(sat) = updated_sat {
                entry.satisfaction = sat;
            }
            if let Some(h) = updated_honesty {
                entry.honesty = h;
            }
            if let Some(s) = updated_shyness {
                entry.shyness = s;
            }
            entry.relationships = updated_rels;
            if let Some(career) = &entry.career {
                if is_working_at_minute(career, minute) {
                    entry.location = PersonLocation::AtWork {
                        workplace: career.workplace_id,
                    };
                    entry.last_story_summary = "Headed straight to work after the visit.".into();
                } else {
                    entry.location = PersonLocation::AtHome {
                        lot: entry.home_lot,
                    };
                    let home_name = lot_names
                        .iter()
                        .find(|(id, _)| *id == entry.home_lot)
                        .map_or("home", |(_, name)| name.as_str());
                    entry.last_story_summary = format!("Returned to {home_name} after visiting.");
                }
            } else {
                entry.location = PersonLocation::AtHome {
                    lot: entry.home_lot,
                };
                entry.last_story_summary = "Returned home after visiting.".into();
            }
        }
    }

    if world.despawn_no_free(entity).is_some() {
        world
            .get_resource_or_insert_with(crate::placement::sale::RetiredIndices::default)
            .retire(entity.index_u32());
    }
}

/// True if sims `a` and `b` have already met. Household residents automatically
/// know fellow household residents; neighbor pairs check `MetRegistry` and `SavedNeighbor.met_sims`.
pub(crate) fn have_met(world: &World, a: SimId, b: SimId) -> bool {
    if a == b {
        return true;
    }
    let a_is_res = crate::edit::living_resident(world, a.0).is_some();
    let b_is_res = crate::edit::living_resident(world, b.0).is_some();
    if a_is_res && b_is_res {
        return true;
    }
    if let Some(met) = world.get_resource::<MetRegistry>() {
        if met.residents.get(&a).is_some_and(|set| set.contains(&b))
            || met.residents.get(&b).is_some_and(|set| set.contains(&a))
        {
            return true;
        }
    }
    if let Some(hood) = world.get_resource::<Neighborhood>() {
        if hood.state.initialized {
            if let Some(na) = hood.state.neighbors.iter().find(|n| n.sim == a) {
                if na.met_sims.binary_search(&b.0).is_ok() {
                    return true;
                }
            }
            if let Some(nb) = hood.state.neighbors.iter().find(|n| n.sim == b) {
                if nb.met_sims.binary_search(&a.0).is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

/// Marks two sims (`a` and `b`) as having met across both `MetRegistry` and `SavedNeighborhood`.
pub(crate) fn mark_met(world: &mut World, a: SimId, b: SimId) {
    if a == b {
        return;
    }
    let a_res = crate::edit::living_resident(world, a.0).is_some();
    let b_res = crate::edit::living_resident(world, b.0).is_some();
    let mut met = world
        .get_resource::<MetRegistry>()
        .cloned()
        .unwrap_or_default();
    if a_res {
        met.residents.entry(a).or_default().insert(b);
    }
    if b_res {
        met.residents.entry(b).or_default().insert(a);
    }
    world.insert_resource(met);
    if let Some(mut hood) = world.get_resource_mut::<Neighborhood>() {
        for (target, other) in [(a.0, b.0), (b.0, a.0)] {
            if let Some(n) = hood.state.neighbors.iter_mut().find(|n| n.sim.0 == target) {
                generator::add_met(&mut n.met_sims, other);
            }
        }
    }
}

/// Current directional feeling from `from` to `to`, checking live ECS `Relationships`
/// first and falling back to off-lot `SavedNeighborhood` records.
pub(crate) fn feeling_between(world: &World, from: SimId, to: SimId) -> f32 {
    if let Some(entity) = present_sim_entity(world, from) {
        if let Some(rels) = world.get::<Relationships>(entity) {
            let live = rels.feeling(to);
            if live != 0.0 || present_sim_entity(world, to).is_some() {
                return live;
            }
        } else if present_sim_entity(world, to).is_some() {
            return 0.0;
        }
    }
    if let Some(hood) = world.get_resource::<Neighborhood>() {
        if let Some(n) = hood.state.neighbors.iter().find(|n| n.sim == from) {
            return feeling_in(&n.relationships, to.0);
        }
        if let Ok(pos) = hood
            .state
            .resident_relationships
            .binary_search_by_key(&(from.0, to.0), |(r, n, _)| (*r, *n))
        {
            return hood.state.resident_relationships[pos].2;
        }
    }
    0.0
}

/// Kinship or partner relation between two sims across both household and neighbor ties.
#[cfg(test)]
pub(crate) fn relation_between(
    world: &World,
    a: u32,
    b: u32,
) -> Option<terri_core::layout::Relation> {
    if let Some(family) = world.get_resource::<terri_core::layout::FamilyTies>() {
        if let Some(rel) = family.relation(a, b) {
            return Some(rel);
        }
    }
    world
        .get_resource::<Neighborhood>()
        .and_then(|hood| hood.state.neighbor_family.relation(a, b))
}

/// Increments the neighbor's primary habit trigger count and returns `(kind, new_count, message)`.
pub(crate) fn record_habit_triggered(
    world: &mut World,
    sim_id: SimId,
) -> Option<(NeighborHabitKind, u16, String)> {
    let mut hood = world.get_resource_mut::<Neighborhood>()?;
    let neighbor = hood.state.neighbors.iter_mut().find(|n| n.sim == sim_id)?;
    let habit = neighbor.habits.first_mut()?;
    habit.triggered_count = habit.triggered_count.saturating_add(1);
    let count = habit.triggered_count;
    let kind = habit.kind;
    let msg = kind.action_text(&neighbor.name, count);
    neighbor.last_story_summary = msg.clone();
    Some((kind, count, msg))
}

/// Deterministically hashes neighborhood state into `world_hash` ONLY when initialized,
/// leaving pre-V40 or minimal non-household worlds completely unaffected.
pub(crate) fn hash(world: &World, hasher: &mut FnvHasher) {
    let Some(hood) = world.get_resource::<Neighborhood>() else {
        return;
    };
    if !hood.state.initialized {
        return;
    }
    hasher.write_bytes(b"neighborhood-v1");
    hood.state.rng.hash_into(hasher);
    hasher.write_u64(hood.state.last_story_hour);
    hasher.write_u64(hood.state.neighbors.len() as u64);
    for n in &hood.state.neighbors {
        hasher.write_u64(u64::from(n.sim.0));
        hasher.write_u64(u64::from(n.household_id.0));
        hasher.write_u64(u64::from(n.home_lot.0));
        let loc_tag = match n.location {
            PersonLocation::ActiveLot => 0_u8,
            PersonLocation::AtHome { .. } => 1,
            PersonLocation::AtWork { .. } => 2,
            PersonLocation::AtPark { .. } => 3,
            PersonLocation::VisitingLot { .. } => 4,
        };
        hasher.write_bytes(&[loc_tag, n.shyness, n.honesty]);
        hasher.write_u64(u64::from(n.satisfaction.to_bits()));
        for level in n.needs {
            hasher.write_u64(u64::from(level.to_bits()));
        }
        hasher.write_u64(n.habits.len() as u64);
        for h in &n.habits {
            hasher.write_bytes(&[h.kind.code(), h.intensity]);
            hasher.write_u64(u64::from(h.triggered_count));
        }
        hasher.write_u64(n.met_sims.len() as u64);
        for id in &n.met_sims {
            hasher.write_u64(u64::from(*id));
        }
    }
    let ties = hood.state.neighbor_family.ties();
    hasher.write_u64(ties.len() as u64);
    for (who, to, rel) in ties {
        hasher.write_u64(u64::from(*who));
        hasher.write_u64(u64::from(*to));
        hasher.write_bytes(&[*rel]);
    }
    if let Some(met) = world.get_resource::<MetRegistry>() {
        hasher.write_bytes(b"met-registry-v1");
        hasher.write_u64(met.residents.len() as u64);
        for (res, others) in &met.residents {
            hasher.write_u64(u64::from(res.0));
            hasher.write_u64(others.len() as u64);
            for other in others {
                hasher.write_u64(u64::from(other.0));
            }
        }
    }
}

pub(crate) fn snapshot(world: &World) -> Option<SavedNeighborhood> {
    let hood = world.get_resource::<Neighborhood>()?;
    hood.state.initialized.then(|| hood.state.clone())
}

pub(crate) fn snapshot_met(world: &World) -> Vec<(u32, Vec<u32>)> {
    let Some(met) = world.get_resource::<MetRegistry>() else {
        return Vec::new();
    };
    met.residents
        .iter()
        .map(|(res, set)| (res.0, set.iter().map(|id| id.0).collect()))
        .collect()
}

pub(crate) fn validate_and_restore(
    world: &mut World,
    saved: Option<SavedNeighborhood>,
    met_sims: Vec<(u32, Vec<u32>)>,
) -> Result<(), crate::SaveError> {
    if met_sims.windows(2).any(|p| p[0].0 >= p[1].0) {
        return Err(crate::SaveError::InvalidValue);
    }
    let mut restored_met = MetRegistry::default();
    for (res, list) in met_sims {
        if list.windows(2).any(|p| p[0] >= p[1]) {
            return Err(crate::SaveError::InvalidValue);
        }
        restored_met
            .residents
            .insert(SimId(res), list.into_iter().map(SimId).collect());
    }
    world.insert_resource(restored_met);

    let Some(state) = saved else {
        world.insert_resource(Neighborhood::default());
        return Ok(());
    };
    let mut seen_lots = BTreeSet::new();
    for l in &state.lots {
        if !seen_lots.insert(l.id) {
            return Err(crate::SaveError::InvalidValue);
        }
    }
    let mut seen_households = BTreeSet::new();
    for h in &state.households {
        if !seen_households.insert(h.id) {
            return Err(crate::SaveError::InvalidValue);
        }
    }
    let mut seen_workplaces = BTreeSet::new();
    for w in &state.workplaces {
        if !seen_workplaces.insert(w.id) {
            return Err(crate::SaveError::InvalidValue);
        }
    }
    let mut seen_neighbors = BTreeSet::new();
    for n in &state.neighbors {
        if !seen_neighbors.insert(n.sim)
            || !n.satisfaction.is_finite()
            || n.needs.iter().any(|lvl| !lvl.is_finite())
            || n.relationships.iter().any(|(_, v)| !v.is_finite())
            || n.appearance.validate().is_err()
        {
            return Err(crate::SaveError::InvalidValue);
        }
    }
    if state
        .resident_relationships
        .iter()
        .any(|(_, _, v)| !v.is_finite())
        || state
            .resident_relationships
            .windows(2)
            .any(|p| (p[0].0, p[0].1) >= (p[1].0, p[1].1))
    {
        return Err(crate::SaveError::InvalidValue);
    }
    let known_neighbor = |id: u32| state.neighbors.iter().any(|n| n.sim.0 == id);
    if terri_core::layout::FamilyTies::from_saved(
        state.neighbor_family.ties().to_vec(),
        &known_neighbor,
    )
    .is_none()
    {
        return Err(crate::SaveError::InvalidValue);
    }
    world.insert_resource(Neighborhood { state });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;

    #[test]
    fn neighborhood_generation_is_deterministic_and_separates_traits_from_careers() {
        let mut a = Sim::new_from_shipped_lot();
        let mut b = Sim::new_from_shipped_lot();
        ensure_initialized(a.world_mut());
        ensure_initialized(b.world_mut());
        let hood_a = a.world().resource::<Neighborhood>().state.clone();
        let hood_b = b.world().resource::<Neighborhood>().state.clone();
        assert_eq!(hood_a, hood_b);
        assert_eq!(hood_a.neighbors.len(), 6);
        assert!(hood_a.lots.len() >= 6);
        assert!(!hood_a.workplaces.is_empty());

        // Minority unusual habits (2 out of 6).
        let with_habits = hood_a
            .neighbors
            .iter()
            .filter(|n| !n.habits.is_empty())
            .count();
        assert!(with_habits >= 1 && with_habits < hood_a.neighbors.len());

        // Sibling relation is stored cleanly inside neighbor_family.
        let elena = hood_a.neighbors[1].sim.0;
        let sam = hood_a.neighbors[2].sim.0;
        assert_eq!(
            relation_between(a.world(), elena, sam),
            Some(terri_core::layout::Relation::Sibling)
        );
        assert!(a
            .world()
            .get_resource::<terri_core::layout::FamilyTies>()
            .and_then(|f| f.relation(elena, sam))
            .is_none());
    }

    #[test]
    fn hourly_story_tick_advances_once_per_crossed_hour_without_replay() {
        let mut sim = Sim::new_from_shipped_lot();
        ensure_initialized(sim.world_mut());
        sim.world_mut().resource_mut::<SimClock>().tick = TICKS_PER_SIM_HOUR * 20;
        tick_story_tier(sim.world_mut());
        assert_eq!(
            sim.world().resource::<Neighborhood>().state.last_story_hour,
            20
        );
    }

    #[test]
    fn promote_and_demote_roundtrip_visitor_cleanly_without_losing_identity() {
        let mut sim = Sim::new_from_shipped_lot();
        ensure_initialized(sim.world_mut());
        let mara = SimId(NEIGHBOR_SIM_ID_BASE);
        let entity = promote_to_active_lot(sim.world_mut(), mara).expect("promoted");
        assert!(sim.world().get::<Visitor>(entity).is_some());
        assert_eq!(crate::household::household_size(sim.world()), 3);
        assert_eq!(
            promote_to_active_lot(sim.world_mut(), mara),
            Some(entity),
            "1 entity per SimId"
        );
        demote_to_story_tier(sim.world_mut(), mara);
        assert!(present_sim_entity(sim.world(), mara).is_none());
        assert!(!matches!(
            sim.world().resource::<Neighborhood>().state.neighbors[0].location,
            PersonLocation::VisitingLot { .. }
        ));
    }
}
