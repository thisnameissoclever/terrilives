//! Household get-togethers: invitations, upfront prep cost, conflict and
//! card-cheat refusal visibility, plus-ones, introductions, dinner service,
//! recurring neighbor habits, and clean arrival/departure (issue #396).

use crate::card_games::CardGames;
use crate::neighborhood::{self, Neighborhood};
use crate::relationship_effects::{record_opinion_change, RelationshipCause};
use crate::seating::{EndpointUse, UseKind};
use crate::{Content, SaveError, SocketActionProjection};
use bevy_ecs::prelude::*;
use std::collections::BTreeSet;
use terri_core::neighborhood::{
    gathering_food_cost_cents, GatheringDeclineReason, GatheringGuestStatus, GatheringPhase,
    GuestGoalKind, NeighborHabitKind, PersonLocation, SavedGathering, SavedGatheringDiner,
    SavedGatheringGuest, SavedGatheringHistory, SavedGatheringRuntime, SavedGatherings,
    SavedNeighbor, SavedNeighborhood, SavedOnLotVisitor, GATHERING_FOOD_CENTS_PER_DINER,
};
use terri_core::{
    Agent, AtWork, Blocked, ChainState, Commuting, Eating, FnvHasher, Funds, IntentQueue, NeedId,
    Needs, ObjectFacing, Path, Personality, Position, Reserved, Restless, SimClock, SimId, SimName,
    SmartObject, Socialising, StepWork, Target, TileGrid, Visitor, Wander, TICKS_PER_SIM_HOUR,
};

const DEPARTURE_SAFETY_TICKS: u64 = 45;
const HABIT_DELAY_TICKS: u64 = 18;
const STAGGER_PROMOTE_TICKS: u64 = 6;
const INTRO_OPINION_LIFT: f32 = 0.12;
const DINNER_OPINION_LIFT: f32 = 0.10;
const GATHERING_INTRO_SOCIAL_GAIN: f32 = 12.0;
const GATHERING_COMPANY_SOCIAL_PER_TICK: f32 = 0.35;
const GATHERING_DINNER_HUNGER: f32 = 45.0;
const GATHERING_DINNER_SOCIAL: f32 = 24.0;
const VISITOR_MINGLE_INTERVAL_TICKS: u64 = 18;

pub const AUTONOMOUS_GATHERING_MIN_TICK: u64 = 660;
pub const AUTONOMOUS_GATHERING_CHECK_INTERVAL: u64 = 30;
pub const AUTONOMOUS_GATHERING_COOLDOWN_TICKS: u64 = 720;
pub const AUTONOMOUS_GATHERING_CUSHION_CENTS: i64 = 20_000;
pub const GATHERING_DINNER_TICKS: u16 = 35;
pub const GATHERING_DINNER_TRAVEL_TIMEOUT: u64 = 60;

/// Live gathering runtime resource wrapping saved state, dinner runtime, and feedback.
#[derive(Resource, Clone, Default)]
pub struct Gatherings {
    pub state: SavedGatherings,
    pub runtime: SavedGatheringRuntime,
    pub feedback: Option<String>,
}

impl Gatherings {
    pub(crate) fn has_diner(&self, sim: SimId) -> bool {
        self.runtime.diners.iter().any(|d| d.sim == sim)
    }
}

pub(crate) fn is_eating_dinner(world: &World, person: Entity) -> bool {
    let Some(sim) = world.get::<SimId>(person).copied() else {
        return false;
    };
    world
        .get_resource::<Gatherings>()
        .is_some_and(|g| g.has_diner(sim))
}

pub(crate) fn is_visitor_leaving(world: &World, entity: Entity) -> bool {
    let Some(sim) = world.get::<SimId>(entity).copied() else {
        return false;
    };
    world.get_resource::<Gatherings>().is_some_and(|g| {
        g.state
            .on_lot_visitors
            .iter()
            .any(|v| v.sim == sim && v.leaving)
    })
}

pub(crate) fn is_actively_eating_dinner(world: &World, person: Entity) -> bool {
    if world.get::<Path>(person).is_some()
        || world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
    {
        return false;
    }
    let Some(sim) = world.get::<SimId>(person).copied() else {
        return false;
    };
    world.get_resource::<Gatherings>().is_some_and(|g| {
        g.runtime
            .diners
            .iter()
            .any(|d| d.sim == sim && d.seated && d.remaining_ticks > 0)
    })
}

pub(crate) fn uses_chair(world: &World, chair: u32) -> bool {
    world
        .get_resource::<Gatherings>()
        .is_some_and(|g| g.runtime.diners.iter().any(|d| d.chair == Some(chair)))
}

pub(crate) fn uses_object(world: &World, object: u32) -> bool {
    world.get_resource::<Gatherings>().is_some_and(|g| {
        g.runtime
            .diners
            .iter()
            .any(|d| d.chair == Some(object) || d.table == Some(object))
    })
}

pub(crate) fn active_claims(world: &World) -> Vec<(SimId, Option<u32>, (i32, i32))> {
    world
        .get_resource::<Gatherings>()
        .map_or_else(Vec::new, |g| {
            g.runtime
                .diners
                .iter()
                .map(|d| (d.sim, d.chair, d.endpoint))
                .collect()
        })
}

pub(crate) fn endpoint_available(world: &World, candidate: EndpointUse, historical: bool) -> bool {
    for (sim, chair, endpoint) in active_claims(world) {
        let Some(owner) = neighborhood::present_sim_entity(world, sim) else {
            continue;
        };
        if crate::seating::endpoints_conflict(
            candidate,
            EndpointUse {
                owner,
                endpoint,
                kind: if chair.is_some() {
                    UseKind::Meal
                } else {
                    UseKind::Standing
                },
            },
            historical,
        ) {
            return false;
        }
    }
    true
}

pub(crate) fn seated_table(world: &World, person: Entity) -> Option<u32> {
    if world.get::<Path>(person).is_some()
        || world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
    {
        return None;
    }
    let sim = world.get::<SimId>(person).copied()?;
    world.get_resource::<Gatherings>().and_then(|g| {
        g.runtime
            .diners
            .iter()
            .find(|d| d.sim == sim && d.seated && d.remaining_ticks > 0 && d.chair.is_some())
            .and_then(|d| d.table)
    })
}

pub(crate) fn seated_projection(world: &World, person: Entity) -> Option<SocketActionProjection> {
    if world.get::<Path>(person).is_some()
        || world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
    {
        return None;
    }
    let sim = world.get::<SimId>(person).copied()?;
    let g = world.get_resource::<Gatherings>()?;
    let diner = g
        .runtime
        .diners
        .iter()
        .find(|d| d.sim == sim && d.seated && d.remaining_ticks > 0)?;
    let chair_idx = diner.chair?;
    let chair = crate::dining::entity(world, chair_idx)?;
    let chair_pos = world.get::<Position>(chair)?;
    let pack = world.resource::<Content>().0;
    let chair_def = pack.object(world.get::<SmartObject>(chair)?.0);
    let chair_facing = world
        .get::<ObjectFacing>(chair)
        .map_or(chair_def.base_facing, |f| f.0);
    let (x, y, facing) = chair_def
        .seat_at(0, chair_pos.x, chair_pos.y, chair_facing)
        .map_or_else(
            || {
                let axis = chair_facing.rotate_axis(0, 1);
                let f = match axis {
                    (1, 0) => 1,
                    (-1, 0) => 2,
                    (0, 1) => 3,
                    _ => 4,
                };
                (chair_pos.x, chair_pos.y, f)
            },
            |s| (s.x, s.y, crate::seating::wire_facing(s.facing)),
        );
    Some(SocketActionProjection {
        x,
        y,
        facing,
        target_entity: chair.index_u32(),
        visual_action: crate::render_buffer::visual_action::SEATED_EAT,
        activity: crate::render_buffer::activity::EATING,
    })
}

pub(crate) fn seated_chair(world: &World, person: Entity) -> Option<Entity> {
    let sim = world.get::<SimId>(person).copied()?;
    let chair = world.get_resource::<Gatherings>().and_then(|g| {
        g.runtime
            .diners
            .iter()
            .find(|d| d.sim == sim && d.seated && d.remaining_ticks > 0)
            .and_then(|d| d.chair)
    })?;
    crate::dining::entity(world, chair)
}

pub(crate) fn standing_projection(world: &World, person: Entity) -> Option<(u32, u32)> {
    if world.get::<Path>(person).is_some()
        || world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
    {
        return None;
    }
    let sim = world.get::<SimId>(person).copied()?;
    let g = world.get_resource::<Gatherings>()?;
    let diner = g
        .runtime
        .diners
        .iter()
        .find(|d| d.sim == sim && d.seated && d.remaining_ticks > 0 && d.chair.is_none())?;
    let pos = world.get::<Position>(person)?;
    let dx = diner.face_target.0 as f32 - pos.x;
    let dy = diner.face_target.1 as f32 - pos.y;
    let facing = if dx == 0.0 && dy == 0.0 {
        crate::render_buffer::facing::POSITIVE_Y
    } else if dx.abs() >= dy.abs() {
        if dx.is_sign_positive() {
            crate::render_buffer::facing::POSITIVE_X
        } else {
            crate::render_buffer::facing::NEGATIVE_X
        }
    } else if dy.is_sign_positive() {
        crate::render_buffer::facing::POSITIVE_Y
    } else {
        crate::render_buffer::facing::NEGATIVE_Y
    };
    Some((crate::render_buffer::visual_action::EAT, facing))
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

    let mut recipients = vec![actor_entity, guest_entity];
    if target_entity != actor_entity && target_entity != guest_entity {
        recipients.push(target_entity);
    }
    for person in recipients {
        let scale = world
            .get::<Personality>(person)
            .map_or(1.0, |p| p.satisfaction[NeedId::Social.index()]);
        if let Some(mut needs) = world.get_mut::<Needs>(person) {
            needs.fill(NeedId::Social, GATHERING_INTRO_SOCIAL_GAIN * scale);
        }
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

fn eating_is_non_interruptible_for_dinner(pack: &terri_data::ContentPack, eating: &Eating) -> bool {
    let Some(definition) = pack.objects.get(eating.object.0 as usize) else {
        return true;
    };
    let Some(action) = definition.interactions.get(eating.interaction as usize) else {
        return true;
    };
    if action.book_reading || crate::pool::is_swimming(action) {
        return true;
    }
    !matches!(
        action.activity,
        None | Some(
            terri_data::CompiledActivity::Sitting
                | terri_data::CompiledActivity::WatchingTv
                | terri_data::CompiledActivity::ListeningRadio
                | terri_data::CompiledActivity::WatchingFish
                | terri_data::CompiledActivity::Lounging
        )
    )
}

fn has_blocking_activity(world: &World, entity: Entity, autonomous: bool) -> bool {
    if world.get::<AtWork>(entity).is_some()
        || world.get::<Commuting>(entity).is_some()
        || is_visitor_leaving(world, entity)
    {
        return true;
    }
    if world
        .get::<IntentQueue>(entity)
        .is_some_and(|q| !q.is_empty())
        || crate::player_actions::has_player_work(world, entity)
    {
        return true;
    }
    let pack = world.resource::<Content>().0;
    if crate::systems::circadian::is_asleep(pack, world.get::<Eating>(entity)) {
        return true;
    }
    if world.get::<crate::bath::BathEpisode>(entity).is_some()
        || world.get::<crate::pool::PoolEpisode>(entity).is_some()
        || world.get::<StepWork>(entity).is_some()
        || world.get::<ChainState>(entity).is_some()
        || world.get::<terri_core::chores::ChoreWork>(entity).is_some()
        || world.get::<crate::reading::PendingShift>(entity).is_some()
    {
        return true;
    }
    if if autonomous {
        crate::card_games::is_participating(world, entity)
    } else {
        crate::card_games::is_in_player_session(world, entity)
    } {
        return true;
    }
    if autonomous
        && (world
            .get::<crate::reading::ReadingJourney>(entity)
            .is_some()
            || (world.get::<Path>(entity).is_some()
                && world.get::<Wander>(entity).is_none()
                && world.get::<Target>(entity).is_none()))
    {
        return true;
    }
    if !autonomous {
        if let Some(j) = world.get::<crate::reading::ReadingJourney>(entity) {
            if j.order.is_some()
                || !matches!(
                    j.stage,
                    terri_core::save_v6::ReadingStage::Fetch
                        | terri_core::save_v6::ReadingStage::Pickup
                )
            {
                return true;
            }
        }
    }
    if let Some(eating) = world.get::<Eating>(entity) {
        if autonomous {
            if eating_is_non_interruptible_for_dinner(pack, eating) {
                return true;
            }
        } else if pack
            .objects
            .get(eating.object.0 as usize)
            .and_then(|d| d.interactions.get(eating.interaction as usize))
            .is_some_and(|action| {
                crate::pool::is_swimming(action)
                    || matches!(
                        action.activity,
                        Some(
                            terri_data::CompiledActivity::UsingToilet
                                | terri_data::CompiledActivity::Showering
                                | terri_data::CompiledActivity::Bathing
                                | terri_data::CompiledActivity::Sleeping
                        )
                    )
            })
        {
            return true;
        }
    }
    if let Some(target) = world.get::<Target>(entity) {
        if let Some(obj) = world.get::<SmartObject>(target.object) {
            let definition = pack.object(obj.0);
            if let Some(action) = definition.interactions.get(target.interaction as usize) {
                if autonomous {
                    if action.book_reading || crate::pool::is_swimming(action) {
                        return true;
                    }
                    if !matches!(
                        action.activity,
                        None | Some(
                            terri_data::CompiledActivity::Sitting
                                | terri_data::CompiledActivity::WatchingTv
                                | terri_data::CompiledActivity::ListeningRadio
                                | terri_data::CompiledActivity::WatchingFish
                                | terri_data::CompiledActivity::Lounging
                        )
                    ) {
                        return true;
                    }
                } else {
                    let critical = pack.tuning.mood_critical_need_level;
                    let critical_bodily_walk = world.get::<Needs>(entity).is_some_and(|needs| {
                        matches!(
                            action.activity,
                            Some(terri_data::CompiledActivity::UsingToilet)
                                if needs.get(NeedId::Bladder) <= critical
                        ) || matches!(
                            action.activity,
                            Some(terri_data::CompiledActivity::Sleeping)
                                if needs.get(NeedId::Energy) <= critical
                        ) || matches!(
                            action.activity,
                            Some(
                                terri_data::CompiledActivity::Showering
                                    | terri_data::CompiledActivity::Bathing
                            ) if needs.get(NeedId::Hygiene) <= critical
                        )
                    });
                    if crate::pool::is_swimming(action) || critical_bodily_walk {
                        return true;
                    }
                }
            }
        } else if world.get::<Agent>(target.object).is_some()
            && crate::card_games::social_is_non_interruptible(world, entity, target.interaction)
        {
            return true;
        }
    }
    crate::card_games::social_busy_for_invite(world, entity, autonomous)
}

fn release_casual_for_dinner(world: &mut World, entity: Entity) {
    crate::card_games::leave_session(world, entity);
    if world
        .get::<crate::reading::ReadingJourney>(entity)
        .is_some()
    {
        let _ = crate::reading::request_return(world, entity);
    }
    if let Some(target) = world.get::<Target>(entity).copied() {
        crate::reservations::release_now(world, entity, target);
    }
    let partner = world.get::<Socialising>(entity).map(|talk| Target {
        object: talk.partner,
        interaction: talk.interaction,
    });
    if let Some(target) = partner {
        crate::reservations::release_now(world, entity, target);
    }
    if world.get::<Socialising>(entity).is_some() {
        let order = crate::social_episode::request_order_id(world, entity);
        crate::social_conflicts::cancel_execution(world, entity, order);
    }
    crate::seating::release(world, entity.index_u32());
    neighborhood::clear_social_and_target_links(world, entity);
    crate::mortality::clear_action(world, entity);
    if let Ok(mut em) = world.get_entity_mut(entity) {
        em.remove::<(Wander, Restless, Blocked, Reserved)>();
    }
}

fn dinner_anchor_and_face(world: &World, host_sim: SimId) -> ((i32, i32), (i32, i32)) {
    let mut tables: Vec<(u32, (i32, i32))> = world
        .try_query::<(Entity, &SmartObject, &Position)>()
        .map_or_else(Vec::new, |mut q| {
            q.iter(world)
                .filter(|(e, _, _)| crate::dining::table_role(world, *e))
                .map(|(e, _, p)| (e.index_u32(), (p.x.round() as i32, p.y.round() as i32)))
                .collect()
        });
    tables.sort_unstable_by_key(|(idx, _)| *idx);
    if let Some((_, table_pos)) = tables.first().copied() {
        return (table_pos, table_pos);
    }
    if let Some(host_entity) = neighborhood::present_sim_entity(world, host_sim) {
        if let Some(tile) = visitor_tile(world, host_entity) {
            return (tile, tile);
        }
    }
    let pack = world.resource::<Content>().0;
    let mut fallback_surfaces: Vec<(u32, (i32, i32))> = world
        .try_query::<(Entity, &SmartObject, &Position)>()
        .map_or_else(Vec::new, |mut q| {
            q.iter(world)
                .filter(|(_, s, _)| {
                    matches!(
                        pack.object(s.0).id.as_str(),
                        "kitchen_counter" | "fridge" | "sofa" | "long_sofa"
                    )
                })
                .map(|(e, _, p)| (e.index_u32(), (p.x.round() as i32, p.y.round() as i32)))
                .collect()
        });
    fallback_surfaces.sort_unstable_by_key(|(idx, _)| *idx);
    if let Some((_, pos)) = fallback_surfaces.first().copied() {
        return (pos, pos);
    }
    exit_tile(world).map_or(((4, 4), (4, 5)), |t| (t, (t.0, t.1 + 1)))
}

fn object_footprint_tiles(world: &World) -> BTreeSet<(i32, i32)> {
    let pack = world.resource::<Content>().0;
    let mut occupied = BTreeSet::new();
    let Some(mut q) = world.try_query::<(&SmartObject, &Position, Option<&ObjectFacing>)>() else {
        return occupied;
    };
    for (smart, pos, facing) in q.iter(world) {
        let fp = crate::placed_footprint(pack, smart.0, facing);
        let ox = pos.x.round() as i32;
        let oy = pos.y.round() as i32;
        for dx in 0..fp.width.max(1) as i32 {
            for dy in 0..fp.depth.max(1) as i32 {
                occupied.insert((ox + dx, oy + dy));
            }
        }
    }
    occupied
}

struct ChairDinnerChoice {
    chair: u32,
    table: Option<u32>,
    endpoint: (i32, i32),
    face_target: (i32, i32),
    steps: Vec<(i32, i32)>,
}

struct StandingDinnerChoice {
    endpoint: (i32, i32),
    face_target: (i32, i32),
    seated: bool,
    steps: Vec<(i32, i32)>,
}

fn choose_chair_for_diner(
    world: &World,
    diner_entity: Entity,
    occupancy: &crate::beds::Occupancy,
    claimed_chairs: &BTreeSet<u32>,
    claimed_endpoints: &BTreeSet<(i32, i32)>,
) -> Option<ChairDinnerChoice> {
    let pos = *world.get::<Position>(diner_entity)?;
    let from = (pos.x.round() as i32, pos.y.round() as i32);
    let mut tables: Vec<Entity> =
        world
            .try_query::<(Entity, &SmartObject)>()
            .map_or_else(Vec::new, |mut q| {
                q.iter(world)
                    .filter(|(e, _)| crate::dining::table_role(world, *e))
                    .map(|(e, _)| e)
                    .collect()
            });
    tables.sort_by_key(|e| e.index_u32());

    let mut chairs: Vec<Entity> =
        world
            .try_query::<(Entity, &SmartObject)>()
            .map_or_else(Vec::new, |mut q| {
                q.iter(world)
                    .filter(|(e, _)| crate::dining::dining_seat(world, *e))
                    .map(|(e, _)| e)
                    .collect()
            });
    chairs.sort_by_key(|e| e.index_u32());

    let grid = world.resource::<TileGrid>();
    let mut best: Option<(bool, usize, ChairDinnerChoice)> = None;

    for chair in chairs {
        let chair_idx = chair.index_u32();
        if claimed_chairs.contains(&chair_idx)
            || crate::dining::object_in_use(world, chair_idx)
            || world.get::<Reserved>(chair).is_some()
            || !occupancy.seat_available(diner_entity, chair, 0)
        {
            continue;
        }
        let table = tables
            .iter()
            .copied()
            .find(|&t| crate::dining::setting_for(world, t, chair).is_some());
        let has_table = table.is_some();
        let face_target = table
            .and_then(|t| world.get::<Position>(t))
            .or_else(|| world.get::<Position>(chair))
            .map_or(from, |p| (p.x.round() as i32, p.y.round() as i32));
        for endpoint in crate::dining::chair_approaches(world, chair) {
            if claimed_endpoints.contains(&endpoint)
                || !crate::dining::chair_contact(world, chair, endpoint)
                || !occupancy.endpoint_available(EndpointUse {
                    owner: diner_entity,
                    endpoint,
                    kind: UseKind::Meal,
                })
            {
                continue;
            }
            let steps = if from == endpoint {
                Some(Vec::new())
            } else {
                grid.find_path(from, endpoint)
                    .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
            };
            let Some(steps) = steps else {
                continue;
            };
            let step_len = steps.len();
            let key = (!has_table, step_len, chair_idx, endpoint);
            if best.as_ref().is_none_or(|(b_nt, b_len, b_choice)| {
                key < (*b_nt, *b_len, b_choice.chair, b_choice.endpoint)
            }) {
                best = Some((
                    !has_table,
                    step_len,
                    ChairDinnerChoice {
                        chair: chair_idx,
                        table: table.map(|t| t.index_u32()),
                        endpoint,
                        face_target,
                        steps,
                    },
                ));
            }
        }
    }

    best.map(|(_, _, choice)| choice)
}

fn choose_standing_spot_for_diner(
    world: &World,
    diner_entity: Entity,
    anchor: (i32, i32),
    face_target: (i32, i32),
    occupancy: &crate::beds::Occupancy,
    object_tiles: &BTreeSet<(i32, i32)>,
    claimed_endpoints: &BTreeSet<(i32, i32)>,
) -> Option<StandingDinnerChoice> {
    let pos = *world.get::<Position>(diner_entity)?;
    let from = (pos.x.round() as i32, pos.y.round() as i32);
    let grid = world.resource::<TileGrid>();

    let mut candidates = Vec::new();
    for radius in 1_i32..=8 {
        for dx in -radius..=radius {
            for dy in -radius..=radius {
                if dx.abs().max(dy.abs()) != radius {
                    continue;
                }
                let ep = (anchor.0 + dx, anchor.1 + dy);
                if !grid.is_walkable(ep.0, ep.1)
                    || object_tiles.contains(&ep)
                    || claimed_endpoints.contains(&ep)
                    || !occupancy.endpoint_available(EndpointUse {
                        owner: diner_entity,
                        endpoint: ep,
                        kind: UseKind::Standing,
                    })
                {
                    continue;
                }
                let dist = dx.abs() + dy.abs();
                candidates.push((dist, ep.0, ep.1));
            }
        }
    }
    candidates.sort_unstable();

    for (_, x, y) in candidates {
        let ep = (x, y);
        if from == ep {
            return Some(StandingDinnerChoice {
                endpoint: ep,
                face_target,
                seated: true,
                steps: Vec::new(),
            });
        }
        if let Some(steps) = grid
            .find_path(from, ep)
            .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
        {
            return Some(StandingDinnerChoice {
                endpoint: ep,
                face_target,
                seated: false,
                steps,
            });
        }
    }

    if grid.is_walkable(from.0, from.1) && !claimed_endpoints.contains(&from) {
        return Some(StandingDinnerChoice {
            endpoint: from,
            face_target,
            seated: true,
            steps: Vec::new(),
        });
    }

    let width = grid.width() as i32;
    let height = grid.height() as i32;
    for y in 0..height {
        for x in 0..width {
            let ep = (x, y);
            if grid.is_walkable(x, y) && !claimed_endpoints.contains(&ep) {
                let steps = if from == ep {
                    Vec::new()
                } else {
                    let Some(steps) = grid
                        .find_path(from, ep)
                        .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
                    else {
                        continue;
                    };
                    steps
                };
                let seated = steps.is_empty() && from == ep;
                return Some(StandingDinnerChoice {
                    endpoint: ep,
                    face_target,
                    seated,
                    steps,
                });
            }
        }
    }
    None
}

fn start_dinner_service(world: &mut World, actor_name: &str, autonomous: bool) -> bool {
    let now = world.resource::<SimClock>().tick;
    let (host_sim, on_lot_guest_sims, leaving_sims) = {
        let Some(g) = world.get_resource::<Gatherings>() else {
            return false;
        };
        let Some(active) = g
            .state
            .active
            .as_ref()
            .filter(|a| a.phase.is_live() && a.dinner_called_tick.is_none())
        else {
            return false;
        };
        let leaving: BTreeSet<SimId> = g
            .state
            .on_lot_visitors
            .iter()
            .filter(|v| v.leaving)
            .map(|v| v.sim)
            .collect();
        let mut guest_sims: Vec<SimId> = active
            .guests
            .iter()
            .filter(|guest| {
                guest.status == GatheringGuestStatus::OnLot && !leaving.contains(&guest.sim)
            })
            .map(|guest| guest.sim)
            .collect();
        guest_sims.sort_unstable();
        (active.host, guest_sims, leaving)
    };

    if on_lot_guest_sims.is_empty() {
        if !autonomous {
            set_feedback(world, "Wait for a guest to arrive before calling dinner.");
        }
        return false;
    }

    let mut diners: Vec<(Entity, SimId)> = Vec::new();
    for guest_sim in &on_lot_guest_sims {
        if !leaving_sims.contains(guest_sim) {
            if let Some(e) = neighborhood::present_sim_entity(world, *guest_sim) {
                if !has_blocking_activity(world, e, autonomous) {
                    diners.push((e, *guest_sim));
                }
            }
        }
    }
    for (res_entity, res_id, _) in resident_entities_and_ids(world) {
        if !has_blocking_activity(world, res_entity, autonomous) {
            diners.push((res_entity, res_id));
        }
    }
    if diners.is_empty() {
        if !autonomous {
            set_feedback(world, "Wait until someone on the lot is free for dinner.");
        }
        return false;
    }

    for &(entity, _) in &diners {
        release_casual_for_dinner(world, entity);
    }

    let (anchor, face_target) = dinner_anchor_and_face(world, host_sim);
    let object_tiles = object_footprint_tiles(world);
    let occupancy = crate::seating::occupancy(world);
    let mut claimed_chairs = BTreeSet::new();
    let mut claimed_endpoints = BTreeSet::new();
    let mut runtime_diners = Vec::with_capacity(diners.len());
    let mut walk_paths = Vec::new();

    for &(entity, sim_id) in &diners {
        if let Some(choice) = choose_chair_for_diner(
            world,
            entity,
            &occupancy,
            &claimed_chairs,
            &claimed_endpoints,
        ) {
            claimed_chairs.insert(choice.chair);
            claimed_endpoints.insert(choice.endpoint);
            let seated = choice.steps.is_empty();
            if !seated {
                walk_paths.push((entity, choice.steps));
            }
            runtime_diners.push(SavedGatheringDiner {
                sim: sim_id,
                chair: Some(choice.chair),
                table: choice.table,
                endpoint: choice.endpoint,
                seated,
                remaining_ticks: GATHERING_DINNER_TICKS,
                total_ticks: GATHERING_DINNER_TICKS,
                face_target: choice.face_target,
            });
        } else if let Some(choice) = choose_standing_spot_for_diner(
            world,
            entity,
            anchor,
            face_target,
            &occupancy,
            &object_tiles,
            &claimed_endpoints,
        ) {
            claimed_endpoints.insert(choice.endpoint);
            if !choice.seated && !choice.steps.is_empty() {
                walk_paths.push((entity, choice.steps));
            }
            runtime_diners.push(SavedGatheringDiner {
                sim: sim_id,
                chair: None,
                table: None,
                endpoint: choice.endpoint,
                seated: choice.seated,
                remaining_ticks: GATHERING_DINNER_TICKS,
                total_ticks: GATHERING_DINNER_TICKS,
                face_target: choice.face_target,
            });
        }
    }

    for (entity, steps) in walk_paths {
        world.entity_mut(entity).insert(Path { steps, cursor: 0 });
    }

    let total_diners = runtime_diners.len();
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

    let completed_at_start: Vec<SimId> = runtime_diners
        .iter()
        .filter(|d| d.seated)
        .map(|d| d.sim)
        .collect();
    let mut gatherings = world.resource_mut::<Gatherings>();
    gatherings.runtime.diners = runtime_diners;
    if let Some(active) = &mut gatherings.state.active {
        active.phase = GatheringPhase::DinnerCalled;
        active.dinner_called_tick = Some(now);
        active.dinners_served = total_diners as u16;
        active.extra_dinners_served = 0;
        for sim in completed_at_start {
            if let Some(guest) = active.guests.iter_mut().find(|row| row.sim == sim) {
                guest.ate_dinner = true;
            }
        }
        let summary =
            format!("{actor_name} called everyone to dinner ({total_diners} gathering to eat).");
        push_note(&mut active.activity_notes, summary);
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
    start_dinner_service(world, &actor_name, false)
}

fn clear_diner_path(world: &mut World, person: Entity) {
    if world.get::<Target>(person).is_none()
        && world.get::<ChainState>(person).is_none()
        && world.get::<Wander>(person).is_none()
        && world.get::<Commuting>(person).is_none()
        && world.get::<AtWork>(person).is_none()
        && world.get::<StepWork>(person).is_none()
        && world.get::<terri_core::chores::ChoreWork>(person).is_none()
        && world
            .get::<crate::reading::ReadingJourney>(person)
            .is_none()
        && world.get::<crate::pool::PoolEpisode>(person).is_none()
        && world.get::<crate::bath::BathEpisode>(person).is_none()
        && world.get::<Eating>(person).is_none()
        && world.get::<Socialising>(person).is_none()
        && !crate::card_games::is_participating(world, person)
        && !is_visitor_leaving(world, person)
    {
        if let Ok(mut em) = world.get_entity_mut(person) {
            em.remove::<Path>();
        }
    }
}

fn has_diner_override(
    world: &World,
    person: Entity,
    sim_id: SimId,
    pack: &terri_data::ContentPack,
    leaving_sims: &BTreeSet<SimId>,
) -> bool {
    world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
        || leaving_sims.contains(&sim_id)
        || world
            .get::<IntentQueue>(person)
            .is_some_and(|q| !q.is_empty())
        || crate::systems::circadian::is_asleep(pack, world.get::<Eating>(person))
        || world.get::<crate::bath::BathEpisode>(person).is_some()
        || world.get::<crate::pool::PoolEpisode>(person).is_some()
        || world.get::<StepWork>(person).is_some()
        || world.get::<ChainState>(person).is_some()
        || world.get::<terri_core::chores::ChoreWork>(person).is_some()
        || world
            .get::<crate::reading::ReadingJourney>(person)
            .is_some()
        || world.get::<Eating>(person).is_some()
        || world.get::<Target>(person).is_some()
        || world.get::<Socialising>(person).is_some()
        || crate::card_games::is_participating(world, person)
}

pub(crate) fn maintain_diners(world: &mut World) {
    let (live, diners_snapshot, leaving_sims) = {
        let Some(g) = world.get_resource::<Gatherings>() else {
            return;
        };
        if g.runtime.diners.is_empty() {
            return;
        }
        let live = g
            .state
            .active
            .as_ref()
            .is_some_and(|a| a.phase.is_live() && a.dinner_called_tick.is_some());
        let leaving: BTreeSet<SimId> = g
            .state
            .on_lot_visitors
            .iter()
            .filter(|v| v.leaving)
            .map(|v| v.sim)
            .collect();
        (live, g.runtime.diners.clone(), leaving)
    };
    if !live {
        clear_all_diners(world);
        return;
    }
    let pack = world.resource::<Content>().0;
    let mut kept = Vec::with_capacity(diners_snapshot.len());
    let mut clear_paths = Vec::new();
    for diner in diners_snapshot {
        let Some(person) = neighborhood::present_sim_entity(world, diner.sim) else {
            continue;
        };
        if has_diner_override(world, person, diner.sim, pack, &leaving_sims) {
            if !diner.seated {
                clear_paths.push(person);
            }
            continue;
        }
        kept.push(diner);
    }
    for person in clear_paths {
        clear_diner_path(world, person);
    }
    if let Some(mut g) = world.get_resource_mut::<Gatherings>() {
        g.runtime.diners = kept;
    }
}

fn remove_diner(world: &mut World, sim_id: SimId) {
    let walking_entity = {
        let Some(mut g) = world.get_resource_mut::<Gatherings>() else {
            return;
        };
        let Some(idx) = g.runtime.diners.iter().position(|d| d.sim == sim_id) else {
            return;
        };
        let removed = g.runtime.diners.remove(idx);
        if !removed.seated {
            neighborhood::present_sim_entity(world, sim_id)
        } else {
            None
        }
    };
    if let Some(entity) = walking_entity {
        clear_diner_path(world, entity);
    }
}

fn clear_all_diners(world: &mut World) {
    let walking_sims: Vec<SimId> = {
        let Some(mut g) = world.get_resource_mut::<Gatherings>() else {
            return;
        };
        let walking = g
            .runtime
            .diners
            .iter()
            .filter(|d| !d.seated)
            .map(|d| d.sim)
            .collect();
        g.runtime.diners.clear();
        walking
    };
    for sim_id in walking_sims {
        if let Some(entity) = neighborhood::present_sim_entity(world, sim_id) {
            clear_diner_path(world, entity);
        }
    }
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
        clear_all_diners(world);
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
    clear_all_diners(world);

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
    gatherings.runtime.diners.clear();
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
    if let Some(sim_id) = world.get::<SimId>(entity).copied() {
        remove_diner(world, sim_id);
    }
    crate::card_games::leave_session(world, entity);
    if let Some(target) = world.get::<Target>(entity).copied() {
        crate::reservations::release_now(world, entity, target);
    }
    if world.get::<terri_core::ChainState>(entity).is_some()
        || world.get::<crate::recipe_actions::Origin>(entity).is_some()
    {
        crate::domestic::abandon(world, entity);
    }
    crate::seating::release(world, entity.index_u32());
    neighborhood::clear_social_and_target_links(world, entity);
    crate::mortality::clear_action(world, entity);
    if let Ok(mut em) = world.get_entity_mut(entity) {
        em.remove::<crate::recipe_actions::ActiveRecipe>();
        em.remove::<(
            crate::recipe_actions::RecipeOrder,
            terri_core::Carrying,
            terri_core::StepWorkTotal,
            crate::bath::BathEpisode,
            terri_core::Wander,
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
    let grid = world.resource::<TileGrid>();
    let steps = grid
        .find_path(from, exit)
        .and_then(|steps| grid.anchor_path((pos.x, pos.y), steps))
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

fn apply_company_social_and_mingle(world: &mut World, now: u64) {
    let (has_present_guest, host_sim, leaving_sims, guest_rows) = {
        let Some(g) = world.get_resource::<Gatherings>() else {
            return;
        };
        let Some(a) = g.state.active.as_ref() else {
            return;
        };
        if !matches!(
            a.phase,
            GatheringPhase::Arriving | GatheringPhase::Active | GatheringPhase::DinnerCalled
        ) {
            return;
        }
        let leaving: BTreeSet<SimId> = g
            .state
            .on_lot_visitors
            .iter()
            .filter(|v| v.leaving)
            .map(|v| v.sim)
            .collect();
        let present_guests: Vec<(SimId, Option<u64>)> = a
            .guests
            .iter()
            .filter(|guest| {
                guest.status == GatheringGuestStatus::OnLot && !leaving.contains(&guest.sim)
            })
            .map(|guest| (guest.sim, guest.arrived_tick))
            .collect();
        (!present_guests.is_empty(), a.host, leaving, present_guests)
    };
    if !has_present_guest {
        return;
    }

    let pack = world.resource::<Content>().0;
    let mut active_people: Vec<(Entity, SimId, (i32, i32))> = Vec::new();
    for (res_entity, res_id, _) in resident_entities_and_ids(world) {
        if world.get::<AtWork>(res_entity).is_some()
            || world.get::<Commuting>(res_entity).is_some()
            || crate::systems::circadian::is_asleep(pack, world.get::<Eating>(res_entity))
            || world.get::<crate::bath::BathEpisode>(res_entity).is_some()
        {
            continue;
        }
        if let Some(tile) = visitor_tile(world, res_entity) {
            active_people.push((res_entity, res_id, tile));
        }
    }
    for &(guest_sim, _) in &guest_rows {
        if leaving_sims.contains(&guest_sim) {
            continue;
        }
        let Some(entity) = neighborhood::present_sim_entity(world, guest_sim) else {
            continue;
        };
        if crate::systems::circadian::is_asleep(pack, world.get::<Eating>(entity))
            || world.get::<crate::bath::BathEpisode>(entity).is_some()
        {
            continue;
        }
        if let Some(tile) = visitor_tile(world, entity) {
            active_people.push((entity, guest_sim, tile));
        }
    }

    for &(entity, _, _) in &active_people {
        let scale = world
            .get::<Personality>(entity)
            .map_or(1.0, |p| p.satisfaction[NeedId::Social.index()]);
        if let Some(mut needs) = world.get_mut::<Needs>(entity) {
            needs.fill(NeedId::Social, GATHERING_COMPANY_SOCIAL_PER_TICK * scale);
        }
    }

    for (idx, &(guest_sim, arrived_opt)) in guest_rows.iter().enumerate() {
        let Some(arrived) = arrived_opt else {
            continue;
        };
        let Some(entity) = neighborhood::present_sim_entity(world, guest_sim) else {
            continue;
        };
        if is_eating_dinner(world, entity)
            || crate::card_games::is_participating(world, entity)
            || !is_visitor_idle(world, entity)
        {
            continue;
        }
        let elapsed = now.saturating_sub(arrived);
        if elapsed < 12 || !(elapsed + idx as u64).is_multiple_of(VISITOR_MINGLE_INTERVAL_TICKS) {
            continue;
        }
        let Some(from) = visitor_tile(world, entity) else {
            continue;
        };
        let host_tile = active_people
            .iter()
            .find(|(_, sim, _)| *sim == host_sim)
            .map(|(_, _, tile)| *tile);
        let fallback_tile = active_people
            .iter()
            .filter(|(e, _, tile)| *e != entity && *tile != from)
            .map(|(_, _, tile)| *tile)
            .nth(idx % active_people.len().max(1));
        if let Some(target_tile) = host_tile.filter(|t| *t != from).or(fallback_tile) {
            send_visitor_adjacent_to(world, entity, target_tile, terri_core::Footprint::SINGLE);
        }
    }
}

fn maybe_call_autonomous_dinner(world: &mut World, now: u64) {
    let (host_sim, guests_ready, min_time_ok) = {
        let Some(g) = world.get_resource::<Gatherings>() else {
            return;
        };
        let Some(a) = g.state.active.as_ref() else {
            return;
        };
        if a.phase != GatheringPhase::Active || a.dinner_called_tick.is_some() {
            return;
        }
        let any_on_lot = a
            .guests
            .iter()
            .any(|guest| guest.status == GatheringGuestStatus::OnLot);
        let all_arrived = !a.guests.iter().any(|guest| {
            matches!(
                guest.status,
                GatheringGuestStatus::Invited | GatheringGuestStatus::EnRoute
            )
        });
        let after_min = now >= a.start_tick.saturating_add(75);
        let after_late = now >= a.start_tick.saturating_add(105);
        (a.host, any_on_lot && (all_arrived || after_late), after_min)
    };
    if !guests_ready || !min_time_ok {
        return;
    }

    let residents = resident_entities_and_ids(world);
    let caller = residents
        .iter()
        .find(|(e, id, _)| *id == host_sim && !has_blocking_activity(world, *e, true))
        .or_else(|| {
            residents
                .iter()
                .find(|(e, _, _)| !has_blocking_activity(world, *e, true))
        });
    let Some((_, _, caller_name)) = caller.cloned() else {
        return;
    };

    let needs_dinner = world.try_query::<(Entity, &Needs)>().is_some_and(|mut q| {
        q.iter(world).any(|(e, n)| {
            world.get::<AtWork>(e).is_none()
                && world.get::<Commuting>(e).is_none()
                && (n.get(NeedId::Hunger) <= 68.0 || n.get(NeedId::Social) <= 68.0)
        })
    });
    if needs_dinner {
        start_dinner_service(world, &caller_name, true);
    }
}

fn tick_gathering_diners(world: &mut World, now: u64) {
    let (live, dinner_called_tick, diners_snapshot, leaving_sims) = {
        let Some(g) = world.get_resource::<Gatherings>() else {
            return;
        };
        let live = g.state.active.as_ref().is_some_and(|a| a.phase.is_live());
        let dinner_tick = g
            .state
            .active
            .as_ref()
            .and_then(|a| a.dinner_called_tick)
            .unwrap_or(now);
        let leaving: BTreeSet<SimId> = g
            .state
            .on_lot_visitors
            .iter()
            .filter(|v| v.leaving)
            .map(|v| v.sim)
            .collect();
        (live, dinner_tick, g.runtime.diners.clone(), leaving)
    };
    if diners_snapshot.is_empty() {
        return;
    }
    if !live {
        clear_all_diners(world);
        return;
    }

    let pack = world.resource::<Content>().0;
    let mut reserved_endpoints: BTreeSet<(i32, i32)> =
        diners_snapshot.iter().map(|d| d.endpoint).collect();
    let mut kept = Vec::with_capacity(diners_snapshot.len());
    let mut completed_guests = Vec::new();
    let mut clear_paths = Vec::new();
    let mut assign_paths = Vec::new();

    for mut diner in diners_snapshot {
        let Some(person) = neighborhood::present_sim_entity(world, diner.sim) else {
            reserved_endpoints.remove(&diner.endpoint);
            continue;
        };
        let has_override = has_diner_override(world, person, diner.sim, pack, &leaving_sims);
        if has_override {
            reserved_endpoints.remove(&diner.endpoint);
            if !diner.seated {
                clear_paths.push(person);
            }
            continue;
        }

        if let Some(chair_idx) = diner.chair {
            let chair_entity = crate::dining::entity(world, chair_idx).filter(|&c| {
                crate::dining::dining_seat(world, c)
                    && crate::dining::chair_contact(world, c, diner.endpoint)
                    && !crate::card_games::uses_chair(world, chair_idx)
            });
            if let Some(chair_entity) = chair_entity {
                if let Some(table_idx) = diner.table {
                    let table_ok = crate::dining::entity(world, table_idx).is_some_and(|t| {
                        crate::dining::table_role(world, t)
                            && crate::dining::setting_for(world, t, chair_entity).is_some()
                    });
                    if !table_ok {
                        diner.table = None;
                    }
                }
            } else {
                diner.chair = None;
                diner.table = None;
            }
        } else {
            diner.table = None;
        }
        if !diner.seated {
            let Some(pos) = world.get::<Position>(person).copied() else {
                reserved_endpoints.remove(&diner.endpoint);
                continue;
            };
            let from = (pos.x.round() as i32, pos.y.round() as i32);
            if from == diner.endpoint && world.get::<Path>(person).is_none() {
                diner.seated = true;
                completed_guests.push(diner.sim);
            } else if now >= dinner_called_tick.saturating_add(GATHERING_DINNER_TRAVEL_TIMEOUT) {
                let grid = world.resource::<TileGrid>();
                let endpoint_taken_by_other =
                    from != diner.endpoint && reserved_endpoints.contains(&from);
                if grid.is_walkable(from.0, from.1) && !endpoint_taken_by_other {
                    reserved_endpoints.remove(&diner.endpoint);
                    reserved_endpoints.insert(from);
                    diner.chair = None;
                    diner.table = None;
                    diner.endpoint = from;
                    diner.seated = true;
                    clear_paths.push(person);
                    completed_guests.push(diner.sim);
                } else {
                    reserved_endpoints.remove(&diner.endpoint);
                    clear_paths.push(person);
                    continue;
                }
            } else if world.get::<Path>(person).is_none() {
                let grid = world.resource::<TileGrid>();
                if let Some(steps) = grid
                    .find_path(from, diner.endpoint)
                    .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
                {
                    if steps.is_empty() && from == diner.endpoint {
                        diner.seated = true;
                        completed_guests.push(diner.sim);
                    } else {
                        assign_paths.push((person, Path { steps, cursor: 0 }));
                    }
                } else {
                    let endpoint_taken_by_other =
                        from != diner.endpoint && reserved_endpoints.contains(&from);
                    if grid.is_walkable(from.0, from.1) && !endpoint_taken_by_other {
                        reserved_endpoints.remove(&diner.endpoint);
                        reserved_endpoints.insert(from);
                        diner.chair = None;
                        diner.table = None;
                        diner.endpoint = from;
                        diner.seated = true;
                        completed_guests.push(diner.sim);
                    } else {
                        reserved_endpoints.remove(&diner.endpoint);
                        continue;
                    }
                }
            }
        }

        if diner.seated && diner.remaining_ticks > 0 {
            let total = f32::from(diner.total_ticks.max(1));
            let (hunger_scale, social_scale) =
                world.get::<Personality>(person).map_or((1.0, 1.0), |p| {
                    (
                        p.satisfaction[NeedId::Hunger.index()],
                        p.satisfaction[NeedId::Social.index()],
                    )
                });
            if let Some(mut needs) = world.get_mut::<Needs>(person) {
                needs.fill(
                    NeedId::Hunger,
                    (GATHERING_DINNER_HUNGER / total) * hunger_scale,
                );
                needs.fill(
                    NeedId::Social,
                    (GATHERING_DINNER_SOCIAL / total) * social_scale,
                );
            }
            diner.remaining_ticks = diner.remaining_ticks.saturating_sub(1);
            if diner.remaining_ticks == 0 {
                completed_guests.push(diner.sim);
                continue;
            }
        }
        if diner.remaining_ticks > 0 {
            if diner.seated {
                world
                    .entity_mut(person)
                    .remove::<(Wander, Restless, Blocked)>();
            }
            kept.push(diner);
        }
    }

    for person in clear_paths {
        clear_diner_path(world, person);
    }
    for (person, path) in assign_paths {
        world.entity_mut(person).insert(path);
    }
    let mut g = world.resource_mut::<Gatherings>();
    g.runtime.diners = kept;
    if let Some(active) = &mut g.state.active {
        for sim in completed_guests {
            if let Some(guest) = active.guests.iter_mut().find(|row| row.sim == sim) {
                guest.ate_dinner = true;
            }
        }
    }
}

pub(crate) fn maybe_start_autonomous(world: &mut World) {
    let now = world.resource::<SimClock>().tick;
    if now < AUTONOMOUS_GATHERING_MIN_TICK
        || !now.is_multiple_of(AUTONOMOUS_GATHERING_CHECK_INTERVAL)
    {
        return;
    }
    let minute = neighborhood::minute_of_day(world, now);
    if !(660..=1200).contains(&minute) {
        return;
    }
    let last_auto = world
        .get_resource::<Gatherings>()
        .map_or(0, |g| g.runtime.last_auto_start_tick);
    if let Some(g) = world.get_resource::<Gatherings>() {
        if !g.state.on_lot_visitors.is_empty()
            || g.state.active.as_ref().is_some_and(|a| a.phase.is_live())
            || (last_auto > 0
                && now.saturating_sub(last_auto) < AUTONOMOUS_GATHERING_COOLDOWN_TICKS)
        {
            return;
        }
    }

    let pack = world.resource::<Content>().0;
    let need_floor = pack.tuning.mood_critical_need_level + 15.0;
    let residents = resident_entities_and_ids(world);
    let mut best_host: Option<(i32, SimId, Entity, String, f32)> = None;
    for &(entity, sim_id, ref name) in &residents {
        if has_blocking_activity(world, entity, true)
            || crate::card_games::is_participating(world, entity)
        {
            continue;
        }
        if crate::shifts::next_start(world, pack, entity, now, 7)
            .is_some_and(|(start, _)| start < now.saturating_add(240))
        {
            continue;
        }
        let Some(needs) = world.get::<Needs>(entity) else {
            continue;
        };
        let bodily_ok = [
            NeedId::Hunger,
            NeedId::Energy,
            NeedId::Bladder,
            NeedId::Hygiene,
            NeedId::Comfort,
        ]
        .into_iter()
        .all(|n| needs.get(n) > need_floor);
        let social = needs.get(NeedId::Social);
        if !bodily_ok || social > 55.0 {
            continue;
        }
        let key = ((social * 100.0).round() as i32, sim_id);
        if best_host
            .as_ref()
            .is_none_or(|(b_soc, b_id, ..)| key < (*b_soc, *b_id))
        {
            best_host = Some((key.0, sim_id, entity, name.clone(), social));
        }
    }

    let Some((_, host_sim, host_entity, host_name, host_social)) = best_host else {
        return;
    };

    let hood = neighborhood::preview_state(world);
    let window_hour = u32::from(minute / 60);
    let window_start = (window_hour * 60) as u16;
    let mut candidates: Vec<(i32, SimId)> = hood
        .neighbors
        .iter()
        .filter(|n| {
            !n.career
                .as_ref()
                .is_some_and(|c| neighborhood::shift_overlaps_window(c, window_start, 180))
                && !has_distrust_against_host(world, n.sim, host_sim)
                && n.needs[NeedId::Energy.index()] >= 25.0
        })
        .map(|n| {
            let feeling = hood
                .resident_relationships
                .binary_search_by_key(&(host_sim.0, n.sim.0), |(r, k, _)| (*r, *k))
                .ok()
                .map_or(0.0, |pos| hood.resident_relationships[pos].2);
            (-(feeling * 100.0).round() as i32, n.sim)
        })
        .collect();
    candidates.sort_unstable();
    let guest_ids: Vec<u32> = candidates.into_iter().take(3).map(|(_, id)| id.0).collect();
    if guest_ids.is_empty() {
        return;
    }

    let total_diners = residents.len() + guest_ids.len();
    let food_cost = gathering_food_cost_cents(total_diners);
    let keep_aside = crate::bills::overview(world).map_or(0, |o| o.keep_aside_cents);
    let funds = world.get_resource::<Funds>().map_or(0, |f| f.0);
    if funds < keep_aside + AUTONOMOUS_GATHERING_CUSHION_CENTS + food_cost {
        return;
    }

    let mut roll = FnvHasher::default();
    roll.write_bytes(b"auto-gathering");
    roll.write_u64(now);
    roll.write_u64(u64::from(host_sim.0));
    roll.write_u64(last_auto);
    let pct = roll.finish() % 100;
    if host_social > 35.0 && pct >= 45 {
        return;
    }

    if schedule_from_command(
        world,
        host_entity.index_u32(),
        window_hour,
        guest_ids,
        Vec::new(),
    ) {
        let host_first = host_name.split_whitespace().next().unwrap_or(&host_name);
        let mut g = world.resource_mut::<Gatherings>();
        g.runtime.last_auto_start_tick = now;
        if let Some(a) = &mut g.state.active {
            a.activity_notes.insert(
                0,
                format!("{host_first} decided to invite friends over for a get-together."),
            );
            if a.activity_notes.len() > 8 {
                let excess = a.activity_notes.len() - 8;
                a.activity_notes.drain(a.activity_notes.len() - excess..);
            }
        }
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
        if is_eating_dinner(world, entity) {
            continue;
        }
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

    // 3b. Fill Social from gathering company and encourage idle visitors to mingle.
    apply_company_social_and_mingle(world, now);

    // 3c. Auto-call dinner during active gatherings and advance diner walking/eating.
    maybe_call_autonomous_dinner(world, now);
    tick_gathering_diners(world, now);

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
        remove_diner(world, sim_id);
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
        runtime: SavedGatheringRuntime::default(),
        feedback: None,
    });
    Ok(())
}

pub(crate) fn snapshot_runtime(world: &World) -> Option<SavedGatheringRuntime> {
    let g = world.get_resource::<Gatherings>()?;
    if g.runtime.diners.is_empty() && g.runtime.last_auto_start_tick == 0 {
        return None;
    }
    Some(g.runtime.clone())
}

pub(crate) fn remove_diner_entity(world: &mut World, entity: Entity) {
    let Some(sim) = world.get::<SimId>(entity).copied() else {
        return;
    };
    let Some(mut g) = world.get_resource_mut::<Gatherings>() else {
        return;
    };
    g.runtime.diners.retain(|d| d.sim != sim);
    g.state.on_lot_visitors.retain(|v| v.sim != sim);
    if let Some(active) = &mut g.state.active {
        for guest in &mut active.guests {
            if guest.sim == sim {
                guest.status = GatheringGuestStatus::Departed;
            }
        }
    }
}

pub(crate) fn reconcile_runtime(world: &mut World) {
    let Some((live_dinner, raw_diners)) = world.get_resource::<Gatherings>().map(|g| {
        let live = g
            .state
            .active
            .as_ref()
            .is_some_and(|a| a.phase.is_live() && a.dinner_called_tick.is_some());
        (live, g.runtime.diners.clone())
    }) else {
        return;
    };
    if raw_diners.is_empty() {
        return;
    }
    let mut clear_paths = Vec::new();
    let mut kept = Vec::new();
    if !live_dinner {
        for diner in &raw_diners {
            if !diner.seated {
                if let Some(person) = neighborhood::present_sim_entity(world, diner.sim) {
                    clear_paths.push(person);
                }
            }
        }
    } else {
        enum ReconcileSlot {
            Keep(SavedGatheringDiner),
            Relocate(Entity, SavedGatheringDiner),
        }
        let mut seen_sims = BTreeSet::new();
        let mut seen_chairs = BTreeSet::new();
        let mut reserved_endpoints = BTreeSet::new();
        let mut slots = Vec::new();
        for mut diner in raw_diners {
            if slots.len() >= crate::save::MAX_LIST_ENTRIES {
                if !diner.seated {
                    if let Some(person) = neighborhood::present_sim_entity(world, diner.sim) {
                        clear_paths.push(person);
                    }
                }
                continue;
            }
            let Some(person) = neighborhood::present_sim_entity(world, diner.sim) else {
                continue;
            };
            if !seen_sims.insert(diner.sim)
                || diner.total_ticks == 0
                || diner.remaining_ticks > diner.total_ticks
                || world.get::<Agent>(person).is_none()
                || world.get::<AtWork>(person).is_some()
                || world.get::<Commuting>(person).is_some()
            {
                if !diner.seated {
                    clear_paths.push(person);
                }
                continue;
            }
            if let Some(chair_idx) = diner.chair {
                let chair_entity = (!seen_chairs.contains(&chair_idx))
                    .then(|| crate::dining::entity(world, chair_idx))
                    .flatten()
                    .filter(|&chair_entity| {
                        crate::dining::dining_seat(world, chair_entity)
                            && crate::dining::chair_contact(world, chair_entity, diner.endpoint)
                            && !crate::card_games::uses_chair(world, chair_idx)
                            && !world
                                .get_resource::<terri_core::save::SavedDining>()
                                .is_some_and(|s| {
                                    s.diners.iter().any(|d| {
                                        d.station == chair_idx || d.chair == Some(chair_idx)
                                    })
                                })
                            && world.get::<Reserved>(chair_entity).is_none()
                            && !world
                                .try_query::<&crate::seating::PhysicalClaim>()
                                .is_some_and(|mut q| {
                                    q.iter(world).any(|c| c.furniture == chair_entity)
                                })
                    });
                if let Some(chair_entity) = chair_entity {
                    if let Some(table_idx) = diner.table {
                        let table_ok = crate::dining::entity(world, table_idx).is_some_and(|t| {
                            crate::dining::table_role(world, t)
                                && crate::dining::setting_for(world, t, chair_entity).is_some()
                        });
                        if !table_ok {
                            diner.table = None;
                        }
                    }
                } else {
                    diner.chair = None;
                    diner.table = None;
                }
            } else {
                diner.table = None;
            }
            let endpoint_ok = {
                let grid = world.resource::<TileGrid>();
                grid.is_walkable(diner.endpoint.0, diner.endpoint.1)
                    && !reserved_endpoints.contains(&diner.endpoint)
            };
            if endpoint_ok {
                if let Some(chair_idx) = diner.chair {
                    seen_chairs.insert(chair_idx);
                }
                reserved_endpoints.insert(diner.endpoint);
                slots.push(ReconcileSlot::Keep(diner));
            } else {
                slots.push(ReconcileSlot::Relocate(person, diner));
            }
        }
        for slot in slots {
            match slot {
                ReconcileSlot::Keep(diner) => kept.push(diner),
                ReconcileSlot::Relocate(person, mut diner) => {
                    diner.chair = None;
                    diner.table = None;
                    let relocated = world.get::<Position>(person).and_then(|pos| {
                        let from = (pos.x.round() as i32, pos.y.round() as i32);
                        let grid = world.resource::<TileGrid>();
                        (grid.is_walkable(from.0, from.1) && !reserved_endpoints.contains(&from))
                            .then_some(from)
                    });
                    if let Some(from) = relocated {
                        reserved_endpoints.insert(from);
                        diner.endpoint = from;
                        diner.seated = true;
                        clear_paths.push(person);
                        kept.push(diner);
                    } else if !diner.seated {
                        clear_paths.push(person);
                    }
                }
            }
        }
    }
    for person in clear_paths {
        clear_diner_path(world, person);
    }
    if let Some(mut g) = world.get_resource_mut::<Gatherings>() {
        g.runtime.diners = kept;
    }
}

pub(crate) fn validate_runtime_live(world: &World) -> Result<(), SaveError> {
    let Some(g) = world.get_resource::<Gatherings>() else {
        return Ok(());
    };
    let runtime = &g.runtime;
    if runtime.diners.len() > crate::save::MAX_LIST_ENTRIES {
        return Err(SaveError::InvalidValue);
    }
    if !runtime.diners.is_empty()
        && !g
            .state
            .active
            .as_ref()
            .is_some_and(|a| a.phase.is_live() && a.dinner_called_tick.is_some())
    {
        return Err(SaveError::InvalidValue);
    }
    let grid = world.resource::<TileGrid>();
    let mut seen_sims = BTreeSet::new();
    let mut seen_chairs = BTreeSet::new();
    let mut seen_endpoints = BTreeSet::new();
    for diner in &runtime.diners {
        if !seen_sims.insert(diner.sim)
            || diner.total_ticks == 0
            || diner.remaining_ticks > diner.total_ticks
        {
            return Err(SaveError::InvalidValue);
        }
        let Some(person) = neighborhood::present_sim_entity(world, diner.sim) else {
            return Err(SaveError::InvalidEntityReference);
        };
        if world.get::<Agent>(person).is_none()
            || world.get::<AtWork>(person).is_some()
            || world.get::<Commuting>(person).is_some()
        {
            return Err(SaveError::InvalidValue);
        }
        if !grid.is_walkable(diner.endpoint.0, diner.endpoint.1)
            || !seen_endpoints.insert(diner.endpoint)
        {
            return Err(SaveError::InvalidValue);
        }
        if let Some(chair_idx) = diner.chair {
            if !seen_chairs.insert(chair_idx) {
                return Err(SaveError::InvalidValue);
            }
            let Some(chair_entity) = crate::dining::entity(world, chair_idx) else {
                return Err(SaveError::InvalidEntityReference);
            };
            if !crate::dining::dining_seat(world, chair_entity)
                || !crate::dining::chair_contact(world, chair_entity, diner.endpoint)
                || crate::card_games::uses_chair(world, chair_idx)
                || world
                    .get_resource::<terri_core::save::SavedDining>()
                    .is_some_and(|s| {
                        s.diners
                            .iter()
                            .any(|d| d.station == chair_idx || d.chair == Some(chair_idx))
                    })
                || world.get::<Reserved>(chair_entity).is_some()
                || world
                    .try_query::<&crate::seating::PhysicalClaim>()
                    .is_some_and(|mut q| q.iter(world).any(|c| c.furniture == chair_entity))
            {
                return Err(SaveError::InvalidValue);
            }
            if let Some(table_idx) = diner.table {
                let Some(table_entity) = crate::dining::entity(world, table_idx) else {
                    return Err(SaveError::InvalidEntityReference);
                };
                if !crate::dining::table_role(world, table_entity)
                    || crate::dining::setting_for(world, table_entity, chair_entity).is_none()
                {
                    return Err(SaveError::InvalidValue);
                }
            }
        } else if diner.table.is_some() {
            return Err(SaveError::InvalidValue);
        }
    }
    Ok(())
}

pub(crate) fn restore_runtime(
    world: &mut World,
    saved: Option<SavedGatheringRuntime>,
) -> Result<(), SaveError> {
    let runtime = saved.unwrap_or_default();
    if let Some(mut g) = world.get_resource_mut::<Gatherings>() {
        g.runtime = runtime;
    } else if !runtime.diners.is_empty() || runtime.last_auto_start_tick != 0 {
        world.insert_resource(Gatherings {
            state: SavedGatherings::default(),
            runtime,
            feedback: None,
        });
    }
    validate_runtime_live(world)
}

pub(crate) fn hash(world: &World, hasher: &mut FnvHasher) {
    let Some(g) = world.get_resource::<Gatherings>() else {
        return;
    };
    let runtime_non_default = !g.runtime.diners.is_empty() || g.runtime.last_auto_start_tick != 0;
    if g.state.active.is_none()
        && g.state.on_lot_visitors.is_empty()
        && g.state.history.is_empty()
        && !runtime_non_default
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
    if runtime_non_default {
        hasher.write_bytes(b"gathering-runtime-v1");
        hasher.write_u64(g.runtime.last_auto_start_tick);
        hasher.write_u64(g.runtime.diners.len() as u64);
        for d in &g.runtime.diners {
            hasher.write_u64(u64::from(d.sim.0));
            hasher.write_u64(d.chair.map_or(u64::MAX, u64::from));
            hasher.write_u64(d.table.map_or(u64::MAX, u64::from));
            hasher.write_u64(d.endpoint.0 as u64);
            hasher.write_u64(d.endpoint.1 as u64);
            hasher.write_bytes(&[u8::from(d.seated)]);
            hasher.write_u64(u64::from(d.remaining_ticks));
            hasher.write_u64(u64::from(d.total_ticks));
            hasher.write_u64(d.face_target.0 as u64);
            hasher.write_u64(d.face_target.1 as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;

    #[test]
    fn leaving_visitor_clears_active_recipe_origin_so_build_and_save_succeed() {
        let mut sim = Sim::new_from_shipped_lot();
        neighborhood::ensure_initialized(sim.world_mut());
        let host = sim
            .world_mut()
            .query_filtered::<&SimId, (With<Agent>, Without<Visitor>)>()
            .iter(sim.world())
            .next()
            .copied()
            .unwrap();
        let guest_sim = sim.world().resource::<Neighborhood>().state.neighbors[0].sim;
        let guest = neighborhood::promote_to_active_lot(sim.world_mut(), guest_sim)
            .expect("neighbor promoted onto lot");
        let pack = sim.world().resource::<Content>().0;
        let (fridge, fridge_def) = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| pack.object(object.0).id == "fridge")
            .map(|(entity, object)| (entity, object.0))
            .unwrap();
        let (row, recipe) = pack
            .object(fridge_def)
            .interactions
            .iter()
            .enumerate()
            .find_map(|(row, action)| {
                let binding = action.recipe.as_ref()?;
                let recipe = pack.chains.iter().position(|c| c.id == binding.recipe)?;
                Some((row as u32, recipe))
            })
            .expect("fridge has a recipe interaction");
        let active_recipe = crate::recipe_actions::begin(pack, fridge_def, row, recipe, fridge);
        sim.world_mut().entity_mut(guest).insert((
            active_recipe,
            crate::recipe_actions::RecipeOrder(99),
            terri_core::Carrying(0),
            terri_core::Fumbled { delta_scale: 0.5 },
        ));
        let now = sim.world().resource::<SimClock>().tick;
        sim.world_mut().insert_resource(Gatherings {
            state: SavedGatherings {
                next_id: 2,
                active: Some(SavedGathering {
                    id: 1,
                    title: "Dinner".into(),
                    host,
                    phase: GatheringPhase::Active,
                    created_tick: now,
                    start_tick: now,
                    end_tick: now,
                    food_cost_cents: 0,
                    dinner_called_tick: None,
                    dinners_served: 0,
                    extra_dinners_served: 0,
                    guests: vec![SavedGatheringGuest {
                        sim: guest_sim,
                        plus_one_of: None,
                        status: GatheringGuestStatus::OnLot,
                        decline_reason: GatheringDeclineReason::None,
                        goal: GuestGoalKind::CatchUpWithHost,
                        arrived_tick: Some(now),
                        ate_dinner: false,
                        introduced_to_count: 0,
                        habit_acted: true,
                    }],
                    activity_notes: Vec::new(),
                }),
                on_lot_visitors: vec![SavedOnLotVisitor {
                    sim: guest_sim,
                    entity_hint: Some(guest.index_u32()),
                    arrived_tick: now,
                    depart_after_tick: now,
                    leaving: false,
                }],
                history: Vec::new(),
                rng: terri_core::SimRng::from_seed(7),
            },
            runtime: SavedGatheringRuntime::default(),
            feedback: None,
        });
        tick(sim.world_mut());
        assert!(sim.world().get::<ChainState>(guest).is_none());
        assert!(sim
            .world()
            .get::<crate::recipe_actions::Origin>(guest)
            .is_none());
        assert!(sim
            .world()
            .get::<crate::recipe_actions::RecipeActivity>(guest)
            .is_none());
        assert!(sim
            .world()
            .get::<crate::recipe_actions::RecipeOrder>(guest)
            .is_none());
        assert!(sim.world().get::<terri_core::Carrying>(guest).is_none());
        assert!(sim.world().get::<terri_core::Fumbled>(guest).is_none());
        assert_eq!(sim.begin_build(), Ok(()), "{:?}", sim.build_diagnosis());
        sim.end_build().unwrap();
        let saved = sim.save_snapshot_v42();
        let mut restored = Sim::new_with_lot(1, 1);
        restored.load_snapshot_v42(saved.clone()).unwrap();
        assert_eq!(restored.save_snapshot_v42(), saved);
    }

    #[test]
    fn leaving_visitor_clears_domestic_seat_bath_and_anchors_exit_path() {
        let mut sim = Sim::new_from_shipped_lot();
        neighborhood::ensure_initialized(sim.world_mut());
        let host = sim
            .world_mut()
            .query_filtered::<&SimId, (With<Agent>, Without<Visitor>)>()
            .iter(sim.world())
            .next()
            .copied()
            .unwrap();
        let guest_sim = sim.world().resource::<Neighborhood>().state.neighbors[0].sim;
        let guest = neighborhood::promote_to_active_lot(sim.world_mut(), guest_sim)
            .expect("neighbor promoted onto lot");
        let pack = sim.world().resource::<Content>().0;
        let (fridge, fridge_def) = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| pack.object(object.0).id == "fridge")
            .map(|(entity, object)| (entity, object.0))
            .unwrap();
        let (row, recipe) = pack
            .object(fridge_def)
            .interactions
            .iter()
            .enumerate()
            .find_map(|(row, action)| {
                let binding = action.recipe.as_ref()?;
                let recipe = pack.chains.iter().position(|c| c.id == binding.recipe)?;
                Some((row as u32, recipe))
            })
            .expect("fridge has a recipe interaction");
        let chair = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(entity, _)| crate::dining::dining_seat(sim.world(), *entity))
            .map(|(entity, _)| entity)
            .expect("shipped lot has a dining chair");
        let exit = exit_tile(sim.world()).expect("shipped lot has a front door");
        let (from_x, from_y) = {
            let grid = sim.world().resource::<TileGrid>();
            (0..grid.width() as i32)
                .flat_map(|x| (0..grid.height() as i32).map(move |y| (x, y)))
                .find(|&(x, y)| {
                    (x, y) != exit
                        && grid.is_walkable(x, y)
                        && grid.segment_can_cross((x as f32 + 0.3, y as f32), (x as f32, y as f32))
                        && grid.find_path((x, y), exit).is_some()
                })
                .expect("shipped lot has an off-exit walkable tile for a fractional position")
        };
        let now = sim.world().resource::<SimClock>().tick;
        let active_recipe = crate::recipe_actions::begin(pack, fridge_def, row, recipe, fridge);
        sim.world_mut().entity_mut(guest).insert((
            Position {
                x: from_x as f32 + 0.3,
                y: from_y as f32,
            },
            active_recipe,
            crate::seating::PhysicalClaim {
                furniture: chair,
                seat: "seat".into(),
                target: Target {
                    object: chair,
                    interaction: 0,
                },
                all: false,
            },
            terri_core::StepWorkTotal { ticks: 5 },
            crate::bath::BathEpisode {
                tub: chair,
                interaction: 0,
                toy: 1,
                total: 5,
                elapsed: 2,
            },
            terri_core::Wander { pause_ticks: 0 },
        ));
        sim.world_mut()
            .insert_resource(terri_core::save::SavedDomestic {
                meals: vec![terri_core::save::SavedMeal {
                    cook: host.0,
                    counter: fridge.index_u32(),
                    table: None,
                    guests: vec![guest_sim.0],
                    claimed: vec![guest_sim.0],
                    collected: Vec::new(),
                    eaten: Vec::new(),
                    scale: 1.0,
                    tick: now,
                    dining_started: false,
                }],
                ..Default::default()
            });
        sim.world_mut().insert_resource(Gatherings {
            state: SavedGatherings {
                next_id: 2,
                active: Some(SavedGathering {
                    id: 1,
                    title: "Dinner".into(),
                    host,
                    phase: GatheringPhase::Active,
                    created_tick: now,
                    start_tick: now,
                    end_tick: now,
                    food_cost_cents: 0,
                    dinner_called_tick: None,
                    dinners_served: 0,
                    extra_dinners_served: 0,
                    guests: vec![SavedGatheringGuest {
                        sim: guest_sim,
                        plus_one_of: None,
                        status: GatheringGuestStatus::OnLot,
                        decline_reason: GatheringDeclineReason::None,
                        goal: GuestGoalKind::CatchUpWithHost,
                        arrived_tick: Some(now),
                        ate_dinner: false,
                        introduced_to_count: 0,
                        habit_acted: true,
                    }],
                    activity_notes: Vec::new(),
                }),
                on_lot_visitors: vec![SavedOnLotVisitor {
                    sim: guest_sim,
                    entity_hint: Some(guest.index_u32()),
                    arrived_tick: now,
                    depart_after_tick: now,
                    leaving: false,
                }],
                history: Vec::new(),
                rng: terri_core::SimRng::from_seed(7),
            },
            runtime: SavedGatheringRuntime::default(),
            feedback: None,
        });
        tick(sim.world_mut());
        assert!(
            sim.world()
                .resource::<terri_core::save::SavedDomestic>()
                .meals
                .is_empty(),
            "departing visitor must abandon their claimed domestic meal"
        );
        assert!(
            sim.world()
                .get::<crate::seating::PhysicalClaim>(guest)
                .is_none(),
            "departing visitor must release their physical seat claim"
        );
        assert!(sim
            .world()
            .get::<terri_core::StepWorkTotal>(guest)
            .is_none());
        assert!(sim.world().get::<crate::bath::BathEpisode>(guest).is_none());
        assert!(sim.world().get::<terri_core::Wander>(guest).is_none());
        let exit_path = sim
            .world()
            .get::<Path>(guest)
            .expect("visitor gets exit path");
        assert_eq!(
            exit_path.steps.first(),
            Some(&(from_x, from_y)),
            "fractional departure position must be anchored to its own tile"
        );
        let saved = sim.save_snapshot_v42();
        let mut restored = Sim::new_with_lot(1, 1);
        restored.load_snapshot_v42(saved.clone()).unwrap();
        assert_eq!(restored.save_snapshot_v42(), saved);
    }
}
