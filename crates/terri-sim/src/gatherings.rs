//! Household get-togethers: invitations, upfront prep cost, conflict and
//! card-cheat refusal visibility, plus-ones, introductions, dinner service,
//! recurring neighbor habits, and clean arrival/departure (issue #396).

use crate::card_games::CardGames;
use crate::neighborhood::{self, Neighborhood};
use crate::relationship_effects::{record_opinion_change, RelationshipCause};
use crate::Content;
use bevy_ecs::prelude::*;
use std::collections::BTreeSet;
use terri_core::neighborhood::{
    gathering_food_cost_cents, GatheringDeclineReason, GatheringGuestStatus, GatheringPhase,
    GuestGoalKind, NeighborHabitKind, PersonLocation, SavedGathering, SavedGatheringGuest,
    SavedGatheringHistory, SavedGatherings, SavedNeighbor, SavedNeighborhood, SavedOnLotVisitor,
    GATHERING_FOOD_CENTS_PER_DINER,
};
use terri_core::{
    Agent, AtWork, Commuting, Eating, FnvHasher, Funds, NeedId, Needs, Path, Position, Reserved,
    SimClock, SimId, SimName, SmartObject, Socialising, Target, TileGrid, Visitor,
    TICKS_PER_SIM_HOUR,
};

const DEPARTURE_SAFETY_TICKS: u64 = 45;
const HABIT_DELAY_TICKS: u64 = 18;
const STAGGER_PROMOTE_TICKS: u64 = 6;
const INTRO_OPINION_LIFT: f32 = 0.12;
const DINNER_OPINION_LIFT: f32 = 0.10;

/// Live gathering runtime resource wrapping saved state and transient feedback.
#[derive(Resource, Clone, Default)]
pub struct Gatherings {
    pub state: SavedGatherings,
    pub feedback: Option<String>,
}

/// Read-only planner row for one persistent neighbor.
#[derive(Debug, Clone)]
pub struct GatheringNeighborOptionView {
    pub sim_id: u32,
    pub name: String,
    pub household_name: String,
    pub home_lot_name: String,
    pub career_title: String,
    pub shift_summary: String,
    pub work_conflict: bool,
    pub distrust_refusal: bool,
    pub feeling_with_host: f32,
    /// Whether the chosen host has already met this neighbor.
    pub met_household: bool,
    pub habit_label: Option<String>,
    pub habit_detail: Option<String>,
    pub plus_one_sim_id: Option<u32>,
    pub plus_one_name: Option<String>,
}

/// Read-only view for the non-blocking Invite neighbors card.
#[derive(Debug, Clone)]
pub struct GatheringPlannerView {
    pub host_entity: u32,
    pub host_sim_id: u32,
    pub host_name: String,
    pub start_hour: u32,
    pub current_hour: u32,
    pub resident_count: u32,
    pub food_cost_per_diner_cents: i64,
    pub household_funds_cents: i64,
    pub active_gathering: bool,
    pub neighbors: Vec<GatheringNeighborOptionView>,
}

/// Guest row inside the active gathering view.
#[derive(Debug, Clone)]
pub struct GatheringGuestView {
    pub sim_id: u32,
    pub entity: Option<u32>,
    pub name: String,
    pub home_lot_name: String,
    pub career_title: String,
    pub plus_one_of: Option<u32>,
    pub status: GatheringGuestStatus,
    pub decline_reason: GatheringDeclineReason,
    pub goal_label: String,
    pub habit_label: Option<String>,
    pub habit_acted: bool,
    pub ate_dinner: bool,
    pub unmet_residents: Vec<(u32, String)>,
}

/// Read-only snapshot of an active or wrapping-up get-together.
#[derive(Debug, Clone)]
pub struct ActiveGatheringView {
    pub id: u64,
    pub title: String,
    pub host_sim_id: u32,
    pub host_name: String,
    pub phase: GatheringPhase,
    pub start_tick: u64,
    pub end_tick: u64,
    pub food_cost_cents: i64,
    pub dinner_called: bool,
    pub dinners_served: u16,
    pub extra_dinners_served: u16,
    pub guests: Vec<GatheringGuestView>,
    pub activity_notes: Vec<String>,
    pub can_call_dinner: bool,
}

/// Read-only neighbor summary for People/Neighbors views and tests.
#[derive(Debug, Clone)]
pub struct NeighborhoodNeighborView {
    pub sim_id: u32,
    pub name: String,
    pub household_name: String,
    pub home_lot_name: String,
    pub location_kind: String,
    pub location_label: String,
    pub tier: String,
    pub career_title: String,
    pub shift_summary: String,
    pub habit_label: Option<String>,
    pub habit_count: u16,
    pub feeling_with_selected: f32,
    /// Whether the selected resident has already met this neighbor.
    pub met_by_household: bool,
    pub last_story_summary: String,
    pub on_lot_entity: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct NeighborhoodOverview {
    pub lot_count: usize,
    pub workplace_count: usize,
    pub household_count: usize,
    pub neighbors: Vec<NeighborhoodNeighborView>,
}

fn resident_entities_and_ids(world: &World) -> Vec<(Entity, SimId, String)> {
    let mut out = world
        .try_query_filtered::<(Entity, &SimId, &SimName), (With<Agent>, Without<Visitor>)>()
        .map_or_else(Vec::new, |mut q| {
            q.iter(world)
                .map(|(e, id, name)| (e, *id, name.0.clone()))
                .collect()
        });
    out.sort_unstable_by_key(|(_, id, _)| id.0);
    out
}

fn living_resident_by_index(world: &World, index: u32) -> Option<(Entity, SimId, String)> {
    let entity = bevy_ecs::entity::EntityIndex::from_raw_u32(index)
        .map(|raw| world.entities().resolve_from_index(raw))
        .filter(|e| world.get_entity(*e).is_ok())?;
    if world.get::<Agent>(entity).is_none() || world.get::<Visitor>(entity).is_some() {
        return None;
    }
    let sim = world.get::<SimId>(entity).copied()?;
    let name = world
        .get::<SimName>(entity)
        .map_or_else(|| format!("Sim {}", sim.0), |n| n.0.clone());
    Some((entity, sim, name))
}

fn format_hour_minute(minute: u16) -> String {
    let m = minute % 1440;
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn shift_summary(career: Option<&terri_core::neighborhood::SavedNeighborCareer>) -> String {
    let Some(c) = career else {
        return "Flexible schedule".into();
    };
    format!(
        "{} to {}",
        format_hour_minute(c.shift_start_minute),
        format_hour_minute(c.shift_end_minute),
    )
}

fn has_distrust_against_host(world: &World, guest: SimId, host_sim: SimId) -> bool {
    let Some(cg) = world.get_resource::<CardGames>() else {
        return false;
    };
    cg.state.distrust.iter().any(|record| {
        record.witness == guest
            && record.cheater == host_sim
            && neighborhood::feeling_between(world, guest, host_sim)
                < crate::card_games::TRUST_RECOVERY_FEELING
    })
}

fn plus_one_candidate<'a>(
    hood: &'a SavedNeighborhood,
    guest: &SavedNeighbor,
) -> Option<&'a SavedNeighbor> {
    hood.neighbors.iter().find(|other| {
        other.sim.0 > guest.sim.0
            && hood.neighbor_family.relation(guest.sim.0, other.sim.0)
                == Some(terri_core::layout::Relation::Sibling)
    })
}

fn push_note(notes: &mut Vec<String>, text: impl Into<String>) {
    notes.push(text.into());
    if notes.len() > 8 {
        let excess = notes.len() - 8;
        notes.drain(0..excess);
    }
}

fn format_decline_reasons(guests: &[SavedGatheringGuest]) -> String {
    let mut labels = Vec::new();
    if guests
        .iter()
        .any(|g| g.decline_reason == GatheringDeclineReason::WorkShiftConflict)
    {
        labels.push("work shifts");
    }
    if guests
        .iter()
        .any(|g| g.decline_reason == GatheringDeclineReason::Exhausted)
    {
        labels.push("exhaustion");
    }
    if guests
        .iter()
        .any(|g| g.decline_reason == GatheringDeclineReason::CardCheatDistrust)
    {
        labels.push("distrust");
    }
    match labels.as_slice() {
        [] => "unavailable guests".into(),
        [only] => (*only).into(),
        [first, second] => format!("{first} or {second}"),
        [first, second, third] => format!("{first}, {second}, or {third}"),
        _ => labels.join(", "),
    }
}

pub(crate) fn planner_view(
    world: &World,
    host_index: u32,
    start_hour: u32,
) -> Option<GatheringPlannerView> {
    let hood = neighborhood::preview_state(world);
    let hood_initialized = world
        .get_resource::<Neighborhood>()
        .is_some_and(|n| n.state.initialized);
    let residents = resident_entities_and_ids(world);
    let (_, host_sim, host_name) =
        living_resident_by_index(world, host_index).or_else(|| residents.first().cloned())?;
    let host_entity = living_resident_by_index(world, host_index)
        .map_or(residents.first()?.0.index_u32(), |(e, _, _)| e.index_u32());
    let now_tick = world.resource::<SimClock>().tick;
    let current_hour = u32::from(neighborhood::minute_of_day(world, now_tick) / 60);
    let start_hour = start_hour % 24;
    let window_start = (start_hour * 60) as u16;
    let active_gathering = world
        .get_resource::<Gatherings>()
        .and_then(|g| g.state.active.as_ref())
        .is_some_and(|a| a.phase.is_live());
    let funds = world.get_resource::<Funds>().map_or(0, |f| f.0);

    let neighbors = hood
        .neighbors
        .iter()
        .map(|n| {
            let household_name = hood
                .households
                .iter()
                .find(|h| h.id == n.household_id)
                .map_or_else(|| "Neighbor home".into(), |h| h.name.clone());
            let home_lot_name = hood
                .lots
                .iter()
                .find(|l| l.id == n.home_lot)
                .map_or_else(|| "Willow Lane".into(), |l| l.name.clone());
            let career_title = n
                .career
                .as_ref()
                .map_or_else(|| "Unemployed".into(), |c| c.title.clone());
            let work_conflict = n
                .career
                .as_ref()
                .is_some_and(|c| neighborhood::shift_overlaps_window(c, window_start, 180));
            let distrust_refusal = has_distrust_against_host(world, n.sim, host_sim);
            let met_household = neighborhood::have_met(world, host_sim, n.sim)
                || n.met_sims.binary_search(&host_sim.0).is_ok();
            let feeling_with_host = if hood_initialized {
                neighborhood::feeling_between(world, host_sim, n.sim)
            } else {
                hood.resident_relationships
                    .binary_search_by_key(&(host_sim.0, n.sim.0), |(r, k, _)| (*r, *k))
                    .ok()
                    .map_or(0.0, |pos| hood.resident_relationships[pos].2)
            };
            let plus_one = plus_one_candidate(&hood, n);
            let habit = n.habits.first();
            GatheringNeighborOptionView {
                sim_id: n.sim.0,
                name: n.name.clone(),
                household_name,
                home_lot_name,
                career_title,
                shift_summary: shift_summary(n.career.as_ref()),
                work_conflict,
                distrust_refusal,
                feeling_with_host,
                met_household,
                habit_label: habit.map(|h| h.kind.label().into()),
                habit_detail: habit.map(|h| h.kind.detail().into()),
                plus_one_sim_id: plus_one.map(|p| p.sim.0),
                plus_one_name: plus_one.map(|p| p.name.clone()),
            }
        })
        .collect();

    Some(GatheringPlannerView {
        host_entity,
        host_sim_id: host_sim.0,
        host_name,
        start_hour,
        current_hour,
        resident_count: residents.len() as u32,
        food_cost_per_diner_cents: GATHERING_FOOD_CENTS_PER_DINER,
        household_funds_cents: funds,
        active_gathering,
        neighbors,
    })
}

pub(crate) fn active_view(world: &World) -> Option<ActiveGatheringView> {
    let gatherings = world.get_resource::<Gatherings>()?;
    let active = gatherings.state.active.as_ref()?;
    if !active.phase.is_live() {
        return None;
    }
    let hood = neighborhood::preview_state(world);
    let residents = resident_entities_and_ids(world);
    let host_name = residents
        .iter()
        .find(|(_, id, _)| *id == active.host)
        .map_or_else(|| format!("Host {}", active.host.0), |(_, _, n)| n.clone());

    let mut on_lot_count = 0usize;
    let guests = active
        .guests
        .iter()
        .map(|g| {
            let neighbor = hood.neighbors.iter().find(|n| n.sim == g.sim);
            let name = neighbor.map_or_else(|| format!("Guest {}", g.sim.0), |n| n.name.clone());
            let home_lot_name = neighbor
                .and_then(|n| hood.lots.iter().find(|l| l.id == n.home_lot))
                .map_or_else(|| "Willow Lane".into(), |l| l.name.clone());
            let career_title = neighbor
                .and_then(|n| n.career.as_ref())
                .map_or_else(|| "Unemployed".into(), |c| c.title.clone());
            let entity = neighborhood::present_sim_entity(world, g.sim).map(|e| e.index_u32());
            if g.status == GatheringGuestStatus::OnLot {
                on_lot_count += 1;
            }
            let unmet_residents = if g.status == GatheringGuestStatus::OnLot {
                residents
                    .iter()
                    .filter(|(res_entity, res_id, _)| {
                        world.get::<AtWork>(*res_entity).is_none()
                            && world.get::<Commuting>(*res_entity).is_none()
                            && !neighborhood::have_met(world, *res_id, g.sim)
                    })
                    .map(|(_, res_id, res_name)| (res_id.0, res_name.clone()))
                    .collect()
            } else {
                Vec::new()
            };
            let habit = neighbor.and_then(|n| n.habits.first());
            GatheringGuestView {
                sim_id: g.sim.0,
                entity,
                name,
                home_lot_name,
                career_title,
                plus_one_of: g.plus_one_of.map(|id| id.0),
                status: g.status,
                decline_reason: g.decline_reason,
                goal_label: g.goal.label().into(),
                habit_label: habit.map(|h| h.kind.label().into()),
                habit_acted: g.habit_acted,
                ate_dinner: g.ate_dinner,
                unmet_residents,
            }
        })
        .collect();

    Some(ActiveGatheringView {
        id: active.id,
        title: active.title.clone(),
        host_sim_id: active.host.0,
        host_name,
        phase: active.phase,
        start_tick: active.start_tick,
        end_tick: active.end_tick,
        food_cost_cents: active.food_cost_cents,
        dinner_called: active.dinner_called_tick.is_some(),
        dinners_served: active.dinners_served,
        extra_dinners_served: active.extra_dinners_served,
        guests,
        activity_notes: active.activity_notes.clone(),
        can_call_dinner: on_lot_count > 0
            && active.dinner_called_tick.is_none()
            && matches!(
                active.phase,
                GatheringPhase::Arriving | GatheringPhase::Active
            ),
    })
}

pub(crate) fn neighborhood_overview(
    world: &World,
    selected_sim: Option<u32>,
) -> NeighborhoodOverview {
    let hood = neighborhood::preview_state(world);
    let hood_initialized = world
        .get_resource::<Neighborhood>()
        .is_some_and(|n| n.state.initialized);
    let residents = resident_entities_and_ids(world);
    let focus_sim = selected_sim
        .map(SimId)
        .or_else(|| residents.first().map(|(_, id, _)| *id))
        .unwrap_or(SimId(0));

    let neighbors = hood
        .neighbors
        .iter()
        .map(|n| {
            let household_name = hood
                .households
                .iter()
                .find(|h| h.id == n.household_id)
                .map_or_else(|| "Neighbor home".into(), |h| h.name.clone());
            let home_lot_name = hood
                .lots
                .iter()
                .find(|l| l.id == n.home_lot)
                .map_or_else(|| "Willow Lane".into(), |l| l.name.clone());
            let (location_kind, location_label, tier) = match n.location {
                PersonLocation::ActiveLot | PersonLocation::VisitingLot { .. } => (
                    "visiting".into(),
                    "Visiting the household".into(),
                    "SimulatedLot".into(),
                ),
                PersonLocation::AtWork { workplace } => {
                    let wp = hood
                        .workplaces
                        .iter()
                        .find(|w| w.id == workplace)
                        .map_or("work", |w| w.name.as_str());
                    ("work".into(), format!("At {wp}"), "StoryNeighbor".into())
                }
                PersonLocation::AtPark { lot } => {
                    let pk = hood
                        .lots
                        .iter()
                        .find(|l| l.id == lot)
                        .map_or("Cedar Park", |l| l.name.as_str());
                    ("park".into(), format!("At {pk}"), "StoryNeighbor".into())
                }
                PersonLocation::AtHome { .. } => (
                    "home".into(),
                    format!("At {home_lot_name}"),
                    "StoryNeighbor".into(),
                ),
            };
            let feeling_with_selected = if hood_initialized {
                neighborhood::feeling_between(world, focus_sim, n.sim)
            } else {
                hood.resident_relationships
                    .binary_search_by_key(&(focus_sim.0, n.sim.0), |(r, k, _)| (*r, *k))
                    .ok()
                    .map_or(0.0, |pos| hood.resident_relationships[pos].2)
            };
            let met_by_household = neighborhood::have_met(world, focus_sim, n.sim)
                || n.met_sims.binary_search(&focus_sim.0).is_ok();
            let habit = n.habits.first();
            NeighborhoodNeighborView {
                sim_id: n.sim.0,
                name: n.name.clone(),
                household_name,
                home_lot_name,
                location_kind,
                location_label,
                tier,
                career_title: n
                    .career
                    .as_ref()
                    .map_or_else(|| "Unemployed".into(), |c| c.title.clone()),
                shift_summary: shift_summary(n.career.as_ref()),
                habit_label: habit.map(|h| h.kind.label().into()),
                habit_count: habit.map_or(0, |h| h.triggered_count),
                feeling_with_selected,
                met_by_household,
                last_story_summary: n.last_story_summary.clone(),
                on_lot_entity: neighborhood::present_sim_entity(world, n.sim)
                    .map(|e| e.index_u32()),
            }
        })
        .collect();

    NeighborhoodOverview {
        lot_count: hood.lots.len(),
        workplace_count: hood.workplaces.len(),
        household_count: hood.households.len(),
        neighbors,
    }
}

pub(crate) fn take_feedback(world: &mut World) -> Option<String> {
    world
        .get_resource_mut::<Gatherings>()
        .and_then(|mut g| g.feedback.take())
}

fn set_feedback(world: &mut World, msg: impl Into<String>) {
    let text = msg.into();
    world
        .get_resource_or_insert_with(Gatherings::default)
        .feedback = Some(text);
}

pub(crate) fn schedule_from_command(
    world: &mut World,
    host: u32,
    start_hour: u32,
    guest_sim_ids: Vec<u32>,
    include_plus_ones: Vec<u32>,
) -> bool {
    neighborhood::ensure_initialized(world);
    if world
        .get_resource::<Gatherings>()
        .and_then(|g| g.state.active.as_ref())
        .is_some_and(|a| a.phase.is_live())
    {
        set_feedback(world, "A get-together is already underway.");
        return false;
    }

    let Some((_, host_sim, host_name)) = living_resident_by_index(world, host) else {
        set_feedback(
            world,
            "Choose a household resident to host the get-together.",
        );
        return false;
    };

    let hood = world.resource::<Neighborhood>().state.clone();
    let residents = resident_entities_and_ids(world);
    let mut unique_guests = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in guest_sim_ids {
        if seen.insert(raw) && hood.neighbors.iter().any(|n| n.sim.0 == raw) {
            unique_guests.push((SimId(raw), None));
        }
    }
    if unique_guests.is_empty() {
        set_feedback(world, "Select at least one neighbor to invite.");
        return false;
    }

    let plus_one_set: BTreeSet<u32> = include_plus_ones.into_iter().collect();
    let mut plus_ones_to_add = Vec::new();
    for &(guest_id, _) in &unique_guests {
        if let Some(sponsor) = hood.neighbors.iter().find(|n| n.sim == guest_id) {
            if let Some(plus_one) = plus_one_candidate(&hood, sponsor) {
                if plus_one_set.contains(&plus_one.sim.0) && seen.insert(plus_one.sim.0) {
                    plus_ones_to_add.push((plus_one.sim, Some(guest_id)));
                }
            }
        }
    }
    unique_guests.extend(plus_ones_to_add);

    let window_hour = start_hour % 24;
    let window_start_minute = (window_hour * 60) as u16;
    let mut guest_rows = Vec::with_capacity(unique_guests.len());
    let mut attending_count = 0usize;
    let mut notes = Vec::new();

    for (guest_sim, plus_one_of) in unique_guests {
        let Some(neighbor) = hood.neighbors.iter().find(|n| n.sim == guest_sim) else {
            continue;
        };
        let mut status = GatheringGuestStatus::Invited;
        let mut decline_reason = GatheringDeclineReason::None;

        if has_distrust_against_host(world, guest_sim, host_sim) {
            status = GatheringGuestStatus::Declined;
            decline_reason = GatheringDeclineReason::CardCheatDistrust;
            push_note(
                &mut notes,
                format!(
                    "{} declined after an earlier card-game cheating incident.",
                    neighbor.name
                ),
            );
        } else if neighbor
            .career
            .as_ref()
            .is_some_and(|c| neighborhood::shift_overlaps_window(c, window_start_minute, 180))
        {
            status = GatheringGuestStatus::Declined;
            decline_reason = GatheringDeclineReason::WorkShiftConflict;
            push_note(
                &mut notes,
                format!("{} declined due to a scheduled work shift.", neighbor.name),
            );
        } else if neighbor.needs[NeedId::Energy.index()] < 18.0 {
            status = GatheringGuestStatus::Declined;
            decline_reason = GatheringDeclineReason::Exhausted;
            push_note(
                &mut notes,
                format!("{} is too exhausted to make it tonight.", neighbor.name),
            );
        } else {
            attending_count += 1;
            if let Some(sponsor_id) = plus_one_of {
                let sponsor_name = hood
                    .neighbors
                    .iter()
                    .find(|n| n.sim == sponsor_id)
                    .map_or("a neighbor", |n| n.name.as_str());
                push_note(
                    &mut notes,
                    format!(
                        "{} is bringing {} along as a plus-one.",
                        sponsor_name, neighbor.name
                    ),
                );
            }
        }

        let goal = if !neighbor.habits.is_empty() {
            GuestGoalKind::BringUsualHabit
        } else if residents
            .iter()
            .any(|(_, res_id, _)| !neighborhood::have_met(world, *res_id, guest_sim))
        {
            GuestGoalKind::MeetSomeoneNew
        } else if plus_one_of.is_some() {
            GuestGoalKind::TryHostsCooking
        } else {
            GuestGoalKind::CatchUpWithHost
        };

        guest_rows.push(SavedGatheringGuest {
            sim: guest_sim,
            plus_one_of,
            status,
            decline_reason,
            goal,
            arrived_tick: None,
            ate_dinner: false,
            introduced_to_count: 0,
            habit_acted: false,
        });
    }

    if attending_count == 0 {
        let joined = format_decline_reasons(&guest_rows);
        set_feedback(
            world,
            format!("Every invited neighbor declined because of {joined}. No money was spent."),
        );
        return false;
    }

    let total_diners = residents.len() + attending_count;
    let food_cost_cents = gathering_food_cost_cents(total_diners);
    let current_funds = world.resource::<Funds>().0;
    if current_funds < food_cost_cents {
        set_feedback(
            world,
            format!(
                "Need ${} for dinner ingredients ({} total diners).",
                food_cost_cents / 100,
                total_diners
            ),
        );
        return false;
    }

    world.resource_mut::<Funds>().0 -= food_cost_cents;

    let now = world.resource::<SimClock>().tick;
    let day_ticks = u64::from(world.resource::<Content>().0.tuning.day_ticks.max(1));
    let hour_ticks = TICKS_PER_SIM_HOUR;
    let now_hour = u32::from(neighborhood::minute_of_day(world, now) / 60);

    let (start_tick, phase) = if window_hour == now_hour {
        (now, GatheringPhase::Arriving)
    } else {
        let day_start = (now / day_ticks) * day_ticks;
        let hour_offset = (u64::from(window_hour) * day_ticks) / 24;
        let candidate = day_start + hour_offset;
        let resolved_start = if candidate + hour_ticks / 2 <= now {
            candidate + day_ticks
        } else {
            candidate
        };
        if resolved_start <= now {
            (now, GatheringPhase::Arriving)
        } else {
            (resolved_start, GatheringPhase::Planned)
        }
    };
    let end_tick = start_tick + hour_ticks * 4;
    let host_first = host_name.split_whitespace().next().unwrap_or(&host_name);
    let title = format!("Dinner at {host_first}'s");
    notes.insert(
        0,
        format!(
            "Invitations sent for {title} (${} food prep for {total_diners} people).",
            food_cost_cents / 100
        ),
    );
    if notes.len() > 8 {
        let excess = notes.len() - 8;
        notes.drain(notes.len() - excess..);
    }

    let mut gatherings = world.get_resource_or_insert_with(Gatherings::default);
    let id = gatherings.state.next_id.max(1);
    gatherings.state.next_id = id.saturating_add(1);
    gatherings.state.active = Some(SavedGathering {
        id,
        title,
        host: host_sim,
        phase,
        created_tick: now,
        start_tick,
        end_tick,
        food_cost_cents,
        dinner_called_tick: None,
        dinners_served: 0,
        extra_dinners_served: 0,
        guests: guest_rows,
        activity_notes: notes,
    });
    gatherings.feedback = None;
    true
}

pub(crate) fn introduce_from_command(
    world: &mut World,
    actor: u32,
    guest_sim_id: u32,
    target_sim_id: u32,
) -> bool {
    let Some((actor_entity, actor_sim, actor_name)) = living_resident_by_index(world, actor) else {
        set_feedback(world, "Only a household resident can make introductions.");
        return false;
    };
    if world.get::<AtWork>(actor_entity).is_some() || world.get::<Commuting>(actor_entity).is_some()
    {
        set_feedback(
            world,
            "That resident must be on the lot to make introductions.",
        );
        return false;
    }
    let guest_sim = SimId(guest_sim_id);
    let target_sim = SimId(target_sim_id);
    if guest_sim == target_sim {
        return false;
    }
    let Some(guest_entity) = neighborhood::present_sim_entity(world, guest_sim) else {
        set_feedback(
            world,
            "Wait until that guest is on the lot to introduce them.",
        );
        return false;
    };
    let Some(target_entity) = neighborhood::present_sim_entity(world, target_sim) else {
        set_feedback(world, "That person is not currently on the lot.");
        return false;
    };
    if world.get::<AtWork>(target_entity).is_some()
        || world.get::<Commuting>(target_entity).is_some()
        || world.get::<Visitor>(target_entity).is_some()
    {
        set_feedback(world, "That person is not currently on the lot.");
        return false;
    }
    let active_valid = world
        .get_resource::<Gatherings>()
        .and_then(|g| g.state.active.as_ref())
        .is_some_and(|a| {
            a.phase.is_live()
                && a.guests
                    .iter()
                    .any(|g| g.sim == guest_sim && g.status == GatheringGuestStatus::OnLot)
        });
    if !active_valid {
        set_feedback(world, "No visiting guest matches that introduction.");
        return false;
    }
    if neighborhood::have_met(world, guest_sim, target_sim) {
        return false;
    }

    neighborhood::mark_met(world, guest_sim, target_sim);
    let _ = actor_sim;
    let guest_name = world
        .get::<SimName>(guest_entity)
        .map_or_else(|| "guest".into(), |n| n.0.clone());
    let target_name = world
        .get::<SimName>(target_entity)
        .map_or_else(|| "resident".into(), |n| n.0.clone());

    let pairs = [(guest_sim.0, target_entity), (target_sim.0, guest_entity)];
    for (responsible, affected) in pairs {
        record_opinion_change(
            world,
            responsible,
            affected,
            INTRO_OPINION_LIFT,
            RelationshipCause::GatheringIntroduction,
        );
    }

    let mut gatherings = world.resource_mut::<Gatherings>();
    if let Some(active) = &mut gatherings.state.active {
        if let Some(row) = active.guests.iter_mut().find(|g| g.sim == guest_sim) {
            row.introduced_to_count = row.introduced_to_count.saturating_add(1);
        }
        let note = if actor_sim == target_sim {
            format!("{actor_name} introduced themselves to {guest_name}.")
        } else {
            format!("{actor_name} introduced {guest_name} to {target_name}.")
        };
        push_note(&mut active.activity_notes, note);
    }
    gatherings.feedback = None;
    true
}

pub(crate) fn call_dinner_from_command(world: &mut World, actor: u32) -> bool {
    let Some((_, _, actor_name)) = living_resident_by_index(world, actor) else {
        set_feedback(
            world,
            "Choose a household resident to call everyone to dinner.",
        );
        return false;
    };
    let now = world.resource::<SimClock>().tick;
    let on_lot_guest_sims: Vec<SimId> = world
        .get_resource::<Gatherings>()
        .and_then(|g| g.state.active.as_ref())
        .filter(|a| a.phase.is_live() && a.dinner_called_tick.is_none())
        .map(|a| {
            a.guests
                .iter()
                .filter(|g| g.status == GatheringGuestStatus::OnLot)
                .map(|g| g.sim)
                .collect()
        })
        .unwrap_or_default();

    if on_lot_guest_sims.is_empty() {
        set_feedback(world, "Wait for a guest to arrive before calling dinner.");
        return false;
    }

    // Count physical dining table seats across the active lot without rejecting extra guests.
    let chair_slots: usize = world
        .query_filtered::<Entity, With<terri_core::SmartObject>>()
        .iter(world)
        .filter(|e| crate::dining::table_role(world, *e))
        .map(|t| crate::dining::table_chairs_with_settings(world, t).len())
        .sum();

    let mut diners: Vec<(Entity, SimId)> = Vec::new();
    for guest_sim in &on_lot_guest_sims {
        if let Some(e) = neighborhood::present_sim_entity(world, *guest_sim) {
            diners.push((e, *guest_sim));
        }
    }
    for (res_entity, res_id, _) in resident_entities_and_ids(world) {
        if world.get::<AtWork>(res_entity).is_none() && world.get::<Commuting>(res_entity).is_none()
        {
            diners.push((res_entity, res_id));
        }
    }

    let total_diners = diners.len();
    let extra_served = total_diners.saturating_sub(chair_slots) as u16;

    for (diner_entity, _) in &diners {
        if let Some(mut needs) = world.get_mut::<Needs>(*diner_entity) {
            needs.fill(NeedId::Hunger, 42.0);
        }
    }

    let host_sim = world
        .resource::<Gatherings>()
        .state
        .active
        .as_ref()
        .map(|a| a.host)
        .unwrap_or(SimId(0));
    let host_entity = neighborhood::present_sim_entity(world, host_sim);

    for &(guest_entity, guest_sim) in &diners {
        if guest_sim == host_sim {
            continue;
        }
        record_opinion_change(
            world,
            host_sim.0,
            guest_entity,
            DINNER_OPINION_LIFT,
            RelationshipCause::GatheringDinner,
        );
        if let Some(h_entity) = host_entity {
            record_opinion_change(
                world,
                guest_sim.0,
                h_entity,
                DINNER_OPINION_LIFT * 0.5,
                RelationshipCause::GatheringDinner,
            );
        }
    }

    let mut gatherings = world.resource_mut::<Gatherings>();
    if let Some(active) = &mut gatherings.state.active {
        active.phase = GatheringPhase::DinnerCalled;
        active.dinner_called_tick = Some(now);
        active.dinners_served = total_diners as u16;
        active.extra_dinners_served = extra_served;
        for g in &mut active.guests {
            if g.status == GatheringGuestStatus::OnLot {
                g.ate_dinner = true;
            }
        }
        let summary = if extra_served > 0 {
            format!(
                "{actor_name} called everyone to dinner. All {total_diners} diners ate ({extra_served} stood with plates beyond the table chairs)."
            )
        } else {
            format!("{actor_name} called everyone to dinner ({total_diners} served at the table).")
        };
        push_note(&mut active.activity_notes, summary);
    }
    gatherings.feedback = None;
    true
}

pub(crate) fn end_from_command(world: &mut World, cancel: bool) -> bool {
    let now = world.resource::<SimClock>().tick;
    let Some(mut gatherings) = world.get_resource_mut::<Gatherings>() else {
        return false;
    };
    let has_visitors = !gatherings.state.on_lot_visitors.is_empty();
    let Some(active) = &mut gatherings.state.active else {
        return false;
    };
    if !active.phase.is_live() {
        return false;
    }

    if active.phase == GatheringPhase::Planned && cancel && !has_visitors {
        let refund = active.food_cost_cents;
        gatherings.state.active = None;
        gatherings.feedback = Some(format!(
            "Planned get-together canceled (${} refunded).",
            refund / 100
        ));
        if refund > 0 {
            world.resource_mut::<Funds>().0 += refund;
        }
        return true;
    }

    active.phase = GatheringPhase::WrappingUp;
    active.end_tick = now;
    for guest in &mut active.guests {
        if matches!(
            guest.status,
            GatheringGuestStatus::Invited | GatheringGuestStatus::EnRoute
        ) {
            guest.status = GatheringGuestStatus::Departed;
        }
    }
    push_note(
        &mut active.activity_notes,
        if cancel {
            "The host wrapped the get-together up early."
        } else {
            "Wrapping up the get-together."
        },
    );
    let mut newly_leaving = Vec::new();
    for v in &mut gatherings.state.on_lot_visitors {
        if !v.leaving {
            v.leaving = true;
            newly_leaving.push(v.sim);
        }
        v.depart_after_tick = v.depart_after_tick.min(now);
    }
    let _ = gatherings;

    for sim_id in newly_leaving {
        if let Some(entity) = neighborhood::present_sim_entity(world, sim_id) {
            send_visitor_to_exit(world, entity);
        }
    }

    if !has_visitors {
        finish_and_archive(world);
    }
    true
}

fn finish_and_archive(world: &mut World) {
    let now = world.resource::<SimClock>().tick;
    let Some(mut gatherings) = world.get_resource_mut::<Gatherings>() else {
        return;
    };
    let Some(mut active) = gatherings.state.active.take() else {
        return;
    };
    active.phase = GatheringPhase::Ended;
    let attendees: Vec<SimId> = active
        .guests
        .iter()
        .filter(|g| {
            g.arrived_tick.is_some()
                && matches!(
                    g.status,
                    GatheringGuestStatus::OnLot | GatheringGuestStatus::Departed
                )
        })
        .map(|g| g.sim)
        .collect();
    let dinners_served = active.dinners_served;
    let introductions_made = active
        .guests
        .iter()
        .map(|g| g.introduced_to_count)
        .fold(0_u8, |acc, c| acc.saturating_add(c));
    gatherings.state.history.push(SavedGatheringHistory {
        id: active.id,
        host: active.host,
        ended_tick: now,
        attendee_ids: attendees,
        dinners_served,
        introductions_made,
    });
}

fn exit_tile(world: &World) -> Option<(i32, i32)> {
    crate::lot_frame::front_door(world).map(|(x, y)| (x as i32, y as i32))
}

fn send_visitor_to_exit(world: &mut World, entity: Entity) {
    crate::card_games::leave_session(world, entity);
    if let Some(target) = world.get::<Target>(entity).copied() {
        crate::reservations::release_now(world, entity, target);
    }
    neighborhood::clear_social_and_target_links(world, entity);
    crate::mortality::clear_action(world, entity);
    if let Ok(mut em) = world.get_entity_mut(entity) {
        em.remove::<(
            terri_core::ChainState,
            terri_core::StepWorkTotal,
            crate::bath::BathEpisode,
            terri_core::Restless,
            terri_core::Blocked,
        )>();
    }
    let Some(exit) = exit_tile(world) else {
        return;
    };
    let Some(pos) = world.get::<Position>(entity).copied() else {
        return;
    };
    let from = (pos.x.round() as i32, pos.y.round() as i32);
    if from == exit {
        return;
    }
    let steps = world
        .resource::<TileGrid>()
        .find_path(from, exit)
        .unwrap_or_default();
    if !steps.is_empty() {
        world.entity_mut(entity).insert(Path { steps, cursor: 0 });
    }
}

fn visitor_tile(world: &World, entity: Entity) -> Option<(i32, i32)> {
    world
        .get::<Position>(entity)
        .map(|pos| (pos.x.round() as i32, pos.y.round() as i32))
}

fn is_visitor_idle(world: &World, entity: Entity) -> bool {
    world.get::<Path>(entity).is_none()
        && world.get::<Target>(entity).is_none()
        && world.get::<Socialising>(entity).is_none()
        && world.get::<Eating>(entity).is_none()
        && world.get::<Reserved>(entity).is_none()
}

fn is_near_footprint(
    tile: (i32, i32),
    anchor: (i32, i32),
    footprint: terri_core::Footprint,
) -> bool {
    let max_x = anchor.0 + footprint.width.max(1) as i32 - 1;
    let max_y = anchor.1 + footprint.depth.max(1) as i32 - 1;
    let dx = if tile.0 < anchor.0 {
        anchor.0 - tile.0
    } else if tile.0 > max_x {
        tile.0 - max_x
    } else {
        0
    };
    let dy = if tile.1 < anchor.1 {
        anchor.1 - tile.1
    } else if tile.1 > max_y {
        tile.1 - max_y
    } else {
        0
    };
    dx + dy <= 2
}

fn send_visitor_adjacent_to(
    world: &mut World,
    entity: Entity,
    anchor: (i32, i32),
    footprint: terri_core::Footprint,
) -> bool {
    let Some(from) = visitor_tile(world, entity) else {
        return false;
    };
    if is_near_footprint(from, anchor, footprint) {
        return false;
    }
    let Some(steps) = world
        .resource::<TileGrid>()
        .find_path_adjacent(from, anchor, footprint)
    else {
        return false;
    };
    if steps.is_empty() {
        return false;
    }
    world.entity_mut(entity).insert(Path { steps, cursor: 0 });
    true
}

fn object_matches_habit(
    pack: &terri_data::ContentPack,
    world: &World,
    entity: Entity,
    obj_id: terri_core::ObjectDefId,
    kind: NeighborHabitKind,
    tier: usize,
) -> bool {
    let id = pack.object(obj_id).id.as_str();
    match (kind, tier) {
        (NeighborHabitKind::DipBringer, 0) => {
            matches!(id, "fridge" | "kitchen_counter" | "stove")
        }
        (NeighborHabitKind::CupAligner, 0) => {
            matches!(id, "kitchen_sink" | "kitchen_counter")
        }
        (NeighborHabitKind::CoasterKeeper | NeighborHabitKind::ChairPairer, 0) => {
            crate::dining::table_role(world, entity) || id == "dining_table"
        }
        (_, 1) => crate::dining::table_role(world, entity) || id == "dining_table",
        (_, 2) => matches!(id, "dining_chair" | "sofa" | "armchair" | "reading_chair"),
        _ => false,
    }
}

fn habit_anchor_for(
    world: &World,
    kind: NeighborHabitKind,
    from: (i32, i32),
) -> Option<((i32, i32), terri_core::Footprint)> {
    let pack = world.resource::<Content>().0;
    let mut objects = world.try_query::<(Entity, &SmartObject, &Position)>()?;
    for tier in 0..=2 {
        let mut best: Option<(i32, i32, i32, u32, terri_core::Footprint)> = None;
        for (entity, smart, pos) in objects.iter(world) {
            if !object_matches_habit(pack, world, entity, smart.0, kind, tier) {
                continue;
            }
            let tx = pos.x.round() as i32;
            let ty = pos.y.round() as i32;
            let dist = (tx - from.0).abs() + (ty - from.1).abs();
            let key = (dist, tx, ty, entity.index_u32());
            if best.is_none_or(|(bd, bx, by, be, _)| key < (bd, bx, by, be)) {
                best = Some((
                    dist,
                    tx,
                    ty,
                    entity.index_u32(),
                    pack.object(smart.0).footprint,
                ));
            }
        }
        if let Some((_, tx, ty, _, footprint)) = best {
            return Some(((tx, ty), footprint));
        }
    }
    None
}

fn goal_anchor_for(
    world: &World,
    host_sim: SimId,
    guest_sim: SimId,
    goal: GuestGoalKind,
    from: (i32, i32),
) -> Option<((i32, i32), terri_core::Footprint)> {
    match goal {
        GuestGoalKind::TryHostsCooking => {
            habit_anchor_for(world, NeighborHabitKind::DipBringer, from)
        }
        GuestGoalKind::CatchUpWithHost => {
            let host_entity = neighborhood::present_sim_entity(world, host_sim)?;
            if world.get::<AtWork>(host_entity).is_some()
                || world.get::<Commuting>(host_entity).is_some()
            {
                return None;
            }
            visitor_tile(world, host_entity).map(|tile| (tile, terri_core::Footprint::SINGLE))
        }
        GuestGoalKind::MeetSomeoneNew => {
            let residents = resident_entities_and_ids(world);
            for (res_entity, res_id, _) in residents {
                if world.get::<AtWork>(res_entity).is_some()
                    || world.get::<Commuting>(res_entity).is_some()
                    || neighborhood::have_met(world, res_id, guest_sim)
                {
                    continue;
                }
                if let Some(tile) = visitor_tile(world, res_entity) {
                    return Some((tile, terri_core::Footprint::SINGLE));
                }
            }
            None
        }
        GuestGoalKind::BringUsualHabit => None,
    }
}

/// Advances Tier 2 hourly neighborhood stories and active get-together lifecycles.
pub(crate) fn tick(world: &mut World) {
    neighborhood::tick_story_tier(world);
    let now = world.resource::<SimClock>().tick;
    let has_active = world
        .get_resource::<Gatherings>()
        .and_then(|g| g.state.active.as_ref())
        .is_some_and(|a| a.phase.is_live());
    if !has_active {
        return;
    }

    // 1. Start planned gathering when start_tick arrives.
    let should_start = {
        let g = world.resource::<Gatherings>();
        let a = g.state.active.as_ref().unwrap();
        a.phase == GatheringPhase::Planned && now >= a.start_tick
    };
    if should_start {
        let mut g = world.resource_mut::<Gatherings>();
        if let Some(a) = &mut g.state.active {
            a.phase = GatheringPhase::Arriving;
            push_note(&mut a.activity_notes, "Guests are on their way over.");
        }
    }

    // 2. Promote attending guests one at a time cleanly through the doorway.
    let promote_target: Option<SimId> = {
        let g = world.resource::<Gatherings>();
        let a = g.state.active.as_ref().unwrap();
        if matches!(
            a.phase,
            GatheringPhase::Arriving | GatheringPhase::Active | GatheringPhase::DinnerCalled
        ) {
            let last_arrival = g.state.on_lot_visitors.iter().map(|v| v.arrived_tick).max();
            let spaced_ok =
                last_arrival.is_none_or(|t| now >= t.saturating_add(STAGGER_PROMOTE_TICKS));
            if spaced_ok {
                a.guests
                    .iter()
                    .find(|guest| {
                        matches!(
                            guest.status,
                            GatheringGuestStatus::Invited | GatheringGuestStatus::EnRoute
                        )
                    })
                    .map(|guest| guest.sim)
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(sim_id) = promote_target {
        if let Some(entity) = neighborhood::promote_to_active_lot(world, sim_id) {
            let end_tick = world
                .resource::<Gatherings>()
                .state
                .active
                .as_ref()
                .map_or(now + 240, |a| a.end_tick);
            let mut g = world.resource_mut::<Gatherings>();
            g.state.on_lot_visitors.push(SavedOnLotVisitor {
                sim: sim_id,
                entity_hint: Some(entity.index_u32()),
                arrived_tick: now,
                depart_after_tick: end_tick,
                leaving: false,
            });
            if let Some(a) = &mut g.state.active {
                if let Some(row) = a.guests.iter_mut().find(|row| row.sim == sim_id) {
                    row.status = GatheringGuestStatus::OnLot;
                    row.arrived_tick = Some(now);
                }
                let all_arrived = a.guests.iter().all(|row| {
                    !matches!(
                        row.status,
                        GatheringGuestStatus::Invited | GatheringGuestStatus::EnRoute
                    )
                });
                if all_arrived && a.phase == GatheringPhase::Arriving {
                    a.phase = GatheringPhase::Active;
                }
            }
        }
    }

    // 3. Approach habit anchors and trigger recurring neighbor habits on-lot without modifying layout.
    let (host_sim_for_goals, can_trigger_habits, on_lot_guest_rows) = {
        let g = world.resource::<Gatherings>();
        let leaving_sims: BTreeSet<SimId> = g
            .state
            .on_lot_visitors
            .iter()
            .filter(|v| v.leaving)
            .map(|v| v.sim)
            .collect();
        let hood = &world.resource::<Neighborhood>().state;
        match g.state.active.as_ref() {
            Some(a) => {
                let trigger_ok = matches!(
                    a.phase,
                    GatheringPhase::Active | GatheringPhase::DinnerCalled
                );
                let rows: Vec<_> = a
                    .guests
                    .iter()
                    .filter(|guest| {
                        guest.status == GatheringGuestStatus::OnLot
                            && !leaving_sims.contains(&guest.sim)
                    })
                    .filter_map(|guest| {
                        let arrived = guest.arrived_tick?;
                        let habit_kind = hood
                            .neighbors
                            .iter()
                            .find(|n| n.sim == guest.sim)
                            .and_then(|n| n.habits.first())
                            .map(|h| h.kind);
                        Some((
                            guest.sim,
                            guest.goal,
                            guest.habit_acted,
                            arrived,
                            habit_kind,
                        ))
                    })
                    .collect();
                (a.host, trigger_ok, rows)
            }
            None => (SimId(0), false, Vec::new()),
        }
    };

    let mut habit_triggers = Vec::new();
    let mut habit_mark_only = Vec::new();
    for (sim_id, goal, habit_acted, arrived, habit_kind) in on_lot_guest_rows {
        let Some(entity) = neighborhood::present_sim_entity(world, sim_id) else {
            continue;
        };
        if !habit_acted {
            if let Some(kind) = habit_kind {
                let near_anchor = match visitor_tile(world, entity) {
                    Some(from) => match habit_anchor_for(world, kind, from) {
                        Some((anchor, footprint)) => {
                            if is_near_footprint(from, anchor, footprint) {
                                true
                            } else {
                                if now >= arrived.saturating_add(1)
                                    && is_visitor_idle(world, entity)
                                {
                                    send_visitor_adjacent_to(world, entity, anchor, footprint);
                                }
                                now >= arrived.saturating_add(30)
                            }
                        }
                        None => now >= arrived.saturating_add(HABIT_DELAY_TICKS),
                    },
                    None => now >= arrived.saturating_add(HABIT_DELAY_TICKS),
                };
                if can_trigger_habits && near_anchor && now >= arrived.saturating_add(12) {
                    habit_triggers.push(sim_id);
                }
            } else if can_trigger_habits && now >= arrived.saturating_add(HABIT_DELAY_TICKS) {
                habit_mark_only.push(sim_id);
            }
        }
        if (habit_kind.is_none() || habit_acted)
            && now >= arrived.saturating_add(2)
            && now <= arrived.saturating_add(4)
            && is_visitor_idle(world, entity)
        {
            if let Some(from) = visitor_tile(world, entity) {
                if let Some((anchor, footprint)) =
                    goal_anchor_for(world, host_sim_for_goals, sim_id, goal, from)
                {
                    send_visitor_adjacent_to(world, entity, anchor, footprint);
                }
            }
        }
    }

    for sim_id in habit_triggers {
        if let Some((_, _, text)) = neighborhood::record_habit_triggered(world, sim_id) {
            let mut g = world.resource_mut::<Gatherings>();
            if let Some(a) = &mut g.state.active {
                if let Some(row) = a.guests.iter_mut().find(|r| r.sim == sim_id) {
                    row.habit_acted = true;
                }
                push_note(&mut a.activity_notes, text);
            }
        } else {
            habit_mark_only.push(sim_id);
        }
    }
    for sim_id in habit_mark_only {
        let mut g = world.resource_mut::<Gatherings>();
        if let Some(a) = &mut g.state.active {
            if let Some(row) = a.guests.iter_mut().find(|r| r.sim == sim_id) {
                row.habit_acted = true;
            }
        }
    }

    // 4. Depart visitors at end_tick, shift start, or critical hunger/energy.
    let minute = neighborhood::minute_of_day(world, now);
    let (end_tick, phase) = {
        let g = world.resource::<Gatherings>();
        let a = g.state.active.as_ref().unwrap();
        (a.end_tick, a.phase)
    };
    let visitor_sims: Vec<SavedOnLotVisitor> =
        world.resource::<Gatherings>().state.on_lot_visitors.clone();

    let mut demote_list = Vec::new();
    let mut start_leaving = Vec::new();
    let mut promote_check_hood = world.resource::<Neighborhood>().state.neighbors.clone();

    for v in visitor_sims {
        let Some(entity) = neighborhood::present_sim_entity(world, v.sim) else {
            demote_list.push(v.sim);
            continue;
        };
        let needs_low = world
            .get::<Needs>(entity)
            .is_some_and(|n| n.get(NeedId::Energy) <= 22.0 || n.get(NeedId::Hunger) <= 22.0);
        let shift_due = promote_check_hood
            .iter_mut()
            .find(|n| n.sim == v.sim)
            .and_then(|n| n.career.as_ref())
            .is_some_and(|c| neighborhood::is_working_at_minute(c, minute));
        let time_up = now >= end_tick || phase == GatheringPhase::WrappingUp;

        if !v.leaving && (time_up || needs_low || shift_due) {
            start_leaving.push((v.sim, entity));
        } else if v.leaving {
            let at_exit = exit_tile(world).is_some_and(|exit| {
                world.get::<Position>(entity).is_some_and(|p| {
                    (p.x.round() as i32, p.y.round() as i32) == exit
                        || world.get::<Path>(entity).is_none()
                })
            });
            let timed_out = now >= v.depart_after_tick.saturating_add(DEPARTURE_SAFETY_TICKS);
            if at_exit || timed_out {
                demote_list.push(v.sim);
            }
        }
    }

    for (sim_id, entity) in start_leaving {
        {
            let mut g = world.resource_mut::<Gatherings>();
            if let Some(row) = g.state.on_lot_visitors.iter_mut().find(|r| r.sim == sim_id) {
                row.leaving = true;
                row.depart_after_tick = row.depart_after_tick.min(now);
            }
        }
        send_visitor_to_exit(world, entity);
    }

    for sim_id in demote_list {
        neighborhood::demote_to_story_tier(world, sim_id);
        let mut g = world.resource_mut::<Gatherings>();
        g.state.on_lot_visitors.retain(|v| v.sim != sim_id);
        if let Some(a) = &mut g.state.active {
            if let Some(row) = a.guests.iter_mut().find(|r| r.sim == sim_id) {
                row.status = GatheringGuestStatus::Departed;
            }
        }
    }

    // 5. Close active gathering once past end_tick / wrapping up and lot is clear.
    if let Some(a) = &mut world.resource_mut::<Gatherings>().state.active {
        if a.phase == GatheringPhase::WrappingUp || now >= a.end_tick {
            for r in &mut a.guests {
                if matches!(
                    r.status,
                    GatheringGuestStatus::Invited | GatheringGuestStatus::EnRoute
                ) {
                    r.status = GatheringGuestStatus::Departed;
                }
            }
        }
    }
    let done = {
        let g = world.resource::<Gatherings>();
        g.state.on_lot_visitors.is_empty()
            && g.state.active.as_ref().is_some_and(|a| {
                (a.phase == GatheringPhase::WrappingUp || now >= a.end_tick)
                    && !a.guests.iter().any(|r| {
                        matches!(
                            r.status,
                            GatheringGuestStatus::Invited
                                | GatheringGuestStatus::EnRoute
                                | GatheringGuestStatus::OnLot
                        )
                    })
            })
    };
    if done {
        finish_and_archive(world);
    }
}

pub(crate) fn snapshot(world: &World) -> Option<SavedGatherings> {
    let g = world.get_resource::<Gatherings>()?;
    if g.state.active.is_none()
        && g.state.on_lot_visitors.is_empty()
        && g.state.history.is_empty()
        && g.state.next_id <= 1
    {
        return None;
    }
    Some(g.state.clone())
}

pub(crate) fn restore(
    world: &mut World,
    saved: Option<SavedGatherings>,
) -> Result<(), crate::SaveError> {
    let visitor_sims: Vec<SimId> = world
        .try_query_filtered::<&SimId, (With<Agent>, With<Visitor>)>()
        .map_or_else(Vec::new, |mut q| q.iter(world).copied().collect());
    let Some(state) = saved else {
        if !visitor_sims.is_empty() {
            return Err(crate::SaveError::InvalidValue);
        }
        world.insert_resource(Gatherings::default());
        return Ok(());
    };
    if !state.on_lot_visitors.is_empty()
        && !state.active.as_ref().is_some_and(|a| a.phase.is_live())
    {
        return Err(crate::SaveError::InvalidValue);
    }
    let mut tracked_visitors = BTreeSet::new();
    for v in &state.on_lot_visitors {
        if !tracked_visitors.insert(v.sim) {
            return Err(crate::SaveError::InvalidValue);
        }
        if neighborhood::present_sim_entity(world, v.sim)
            .is_none_or(|e| world.get::<Visitor>(e).is_none())
        {
            return Err(crate::SaveError::InvalidEntityReference);
        }
    }
    if visitor_sims
        .iter()
        .any(|sim| !tracked_visitors.contains(sim))
    {
        return Err(crate::SaveError::InvalidValue);
    }
    world.insert_resource(Gatherings {
        state,
        feedback: None,
    });
    Ok(())
}

pub(crate) fn hash(world: &World, hasher: &mut FnvHasher) {
    let Some(g) = world.get_resource::<Gatherings>() else {
        return;
    };
    if g.state.active.is_none() && g.state.on_lot_visitors.is_empty() && g.state.history.is_empty()
    {
        return;
    }
    hasher.write_bytes(b"gatherings-v1");
    hasher.write_u64(g.state.next_id);
    g.state.rng.hash_into(hasher);
    hasher.write_u64(g.state.history.len() as u64);
    for h in &g.state.history {
        hasher.write_u64(h.id);
        hasher.write_u64(h.ended_tick);
        hasher.write_u64(u64::from(h.dinners_served));
    }
    hasher.write_u64(g.state.on_lot_visitors.len() as u64);
    for v in &g.state.on_lot_visitors {
        hasher.write_u64(u64::from(v.sim.0));
        hasher.write_u64(v.arrived_tick);
        hasher.write_u64(v.depart_after_tick);
        hasher.write_bytes(&[u8::from(v.leaving)]);
    }
    if let Some(a) = &g.state.active {
        hasher.write_u64(a.id);
        hasher.write_u64(u64::from(a.host.0));
        hasher.write_bytes(&[a.phase.code()]);
        hasher.write_u64(a.start_tick);
        hasher.write_u64(a.end_tick);
        hasher.write_u64(a.food_cost_cents as u64);
        hasher.write_u64(a.dinner_called_tick.unwrap_or(u64::MAX));
        hasher.write_u64(u64::from(a.dinners_served));
        hasher.write_u64(u64::from(a.extra_dinners_served));
        hasher.write_u64(a.guests.len() as u64);
        for guest in &a.guests {
            hasher.write_u64(u64::from(guest.sim.0));
            hasher.write_bytes(&[
                guest.status.code(),
                guest.decline_reason.code(),
                guest.goal.code(),
                u8::from(guest.ate_dinner),
                guest.introduced_to_count,
                u8::from(guest.habit_acted),
            ]);
        }
    }
}
