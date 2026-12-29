//! Autonomous and player-arranged household card games (issue #394).
//!
//! Sessions, participants, and cheating distrust are all keyed by permanent [`SimId`]
//! rather than entity index so household visitors retain their memory when
//! neighborhood features arrive (issue #396).

#[cfg(test)]
mod tests;

use crate::{
    attendance::{manual_work_trip, open_shift, physically_away, sick_days::home_sick},
    compatibility, dining,
    edit::living_entity,
    honesty,
    relationship_dynamics::positive_scale,
    relationship_effects::{record_opinion_change, RelationshipCause},
    seating::{
        endpoint_available as seating_endpoint_available, object_in_use as seating_object_in_use,
        EndpointUse, PhysicalClaim, UseKind,
    },
    shifts, Content, SaveError, SocketActionProjection,
};
use bevy_ecs::prelude::*;
use std::collections::BTreeSet;
use terri_core::{
    card_games::{
        SavedCardGames, SavedCardPhase, SavedCardPlayer, SavedCardReaction, SavedCardReactionKind,
        SavedCardSession, SavedCheatDistrust, SavedCheatEvent, SavedCheatMethod, SavedCheatWitness,
    },
    save::SavedDining,
    Agent, AtWork, Blocked, ChainState, Commuting, Eating, FnvHasher, Hobbies, IntentQueue, NeedId,
    Needs, ObjectFacing, Path, Personality, Position, Relationships, Reserved, Restless, SimClock,
    SimId, SimIdAllocator, SimName, SmartObject, Socialising, StepWork, Target, TileGrid, Traits,
    Wander,
};

pub const MIN_PLAYERS: usize = 2;
pub const MAX_PLAYERS: usize = 4;
pub const SHIFT_TRAVEL_BUFFER_TICKS: u64 = 45;
pub const TRUST_RECOVERY_FEELING: f32 = 0.10;
pub const AUTONOMOUS_START_MIN_TICK: u64 = 660;
pub const AUTONOMOUS_CHECK_INTERVAL: u64 = 15;
pub const AUTONOMOUS_COOLDOWN_TICKS: u64 = 300;
pub const GATHER_TIMEOUT_TICKS: u64 = 45;
pub const BASE_WITNESS_DETECT_PROB: f32 = 0.28;
pub const FRIENDSHIP_PER_HAND: f32 = 0.025;
pub const AUTONOMOUS_START_CHANCE: f32 = 0.45;

const CARD_BODILY_NEEDS: [NeedId; 5] = [
    NeedId::Hunger,
    NeedId::Energy,
    NeedId::Bladder,
    NeedId::Hygiene,
    NeedId::Comfort,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardDeclineReason {
    AtWork,
    ShiftTooSoon {
        next_shift_tick: u64,
    },
    AlreadyPlaying,
    Asleep,
    UrgentNeed,
    Busy,
    RefusedCheat {
        witness: u32,
        cheater: u32,
        method: SavedCheatMethod,
    },
    NoSeat,
    TableBusy,
    InvalidDuration,
    InvalidCount,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardCompanionOption {
    pub sim_id: u32,
    pub entity: u32,
    pub name: String,
    pub honesty: u8,
    pub next_shift_tick: Option<u64>,
    pub available: bool,
    pub reason: Option<CardDeclineReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardGameSetupView {
    pub table: u32,
    pub host: u32,
    pub host_sim_id: u32,
    pub free_chairs: u8,
    pub valid_durations: Vec<u16>,
    pub companions: Vec<CardCompanionOption>,
    pub host_reason: Option<CardDeclineReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardParticipantView {
    pub sim_id: u32,
    pub entity: u32,
    pub name: String,
    pub chair: u32,
    pub seated: bool,
    pub honesty: u8,
    pub hands_won: u16,
    pub friendship_gained_milli: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardWitnessView {
    pub sim_id: u32,
    pub entity: u32,
    pub name: String,
    pub before_feeling: f32,
    pub after_feeling: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardCheatView {
    pub hand_number: u16,
    pub tick: u64,
    pub cheater_sim_id: u32,
    pub cheater_name: String,
    pub method: SavedCheatMethod,
    pub witnesses: Vec<CardWitnessView>,
    pub missed: Vec<(u32, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardReactionView {
    pub speaker_sim_id: u32,
    pub target_sim_id: u32,
    pub kind: SavedCardReactionKind,
    pub tick: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardGameSessionView {
    pub session_id: u64,
    pub table: u32,
    pub host_sim_id: u32,
    pub phase: SavedCardPhase,
    pub start_tick: u64,
    pub end_tick: u64,
    pub remaining_ticks: u16,
    pub planned_duration: u16,
    pub hand_number: u16,
    pub hand_progress_ticks: u16,
    pub hand_total_ticks: u16,
    pub dealer_sim_id: u32,
    pub next_turn_sim_id: u32,
    pub last_winner_sim_id: Option<u32>,
    pub autonomous: bool,
    pub participants: Vec<CardParticipantView>,
    pub last_reaction: Option<CardReactionView>,
    pub resolved_cheat: Option<CardCheatView>,
}

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub(crate) struct CardGames {
    pub state: SavedCardGames,
    /// Transient player-facing notice when a command declines or ends early.
    /// Excluded from Save V39 and `world_hash` like command lifecycle feedback.
    pub feedback: Option<String>,
}

impl CardGames {
    pub(crate) fn has_sim(&self, sim: SimId) -> bool {
        self.state
            .sessions
            .iter()
            .any(|s| s.participants.iter().any(|p| p.sim == sim))
    }

    pub(crate) fn uses_object(&self, object: u32) -> bool {
        self.state
            .sessions
            .iter()
            .any(|s| s.table == object || s.participants.iter().any(|p| p.chair == object))
    }

    pub(crate) fn uses_chair(&self, chair: u32) -> bool {
        self.state
            .sessions
            .iter()
            .any(|s| s.participants.iter().any(|p| p.chair == chair))
    }

    pub(crate) fn active_claims(&self) -> impl Iterator<Item = (SimId, u32, (i32, i32))> + '_ {
        self.state
            .sessions
            .iter()
            .flat_map(|s| s.participants.iter().map(|p| (p.sim, p.chair, p.endpoint)))
    }
}

pub(crate) fn hour_ticks(world: &World) -> u16 {
    let day = world.resource::<Content>().0.tuning.day_ticks;
    (day / 24).max(1) as u16
}

pub(crate) fn valid_durations(world: &World) -> [u16; 3] {
    let h = hour_ticks(world);
    [h, h.saturating_mul(2), h.saturating_mul(3)]
}

pub(crate) fn hand_ticks(world: &World) -> u16 {
    (hour_ticks(world) / 2).max(10)
}

pub(crate) fn is_participating(world: &World, person: Entity) -> bool {
    let Some(sim) = world.get::<SimId>(person).copied() else {
        return false;
    };
    world
        .get_resource::<CardGames>()
        .is_some_and(|cg| cg.has_sim(sim))
}

pub(crate) fn is_in_player_session(world: &World, person: Entity) -> bool {
    let Some(sim) = world.get::<SimId>(person).copied() else {
        return false;
    };
    world.get_resource::<CardGames>().is_some_and(|cg| {
        cg.state
            .sessions
            .iter()
            .any(|s| !s.autonomous && s.participants.iter().any(|p| p.sim == sim))
    })
}

pub(crate) fn is_seated(world: &World, person: Entity) -> bool {
    let Some(sim) = world.get::<SimId>(person).copied() else {
        return false;
    };
    world.get_resource::<CardGames>().is_some_and(|cg| {
        cg.state
            .sessions
            .iter()
            .flat_map(|s| s.participants.iter())
            .any(|p| p.sim == sim && p.seated)
    })
}

pub(crate) fn seated_table(world: &World, person: Entity) -> Option<u32> {
    let sim = world.get::<SimId>(person).copied()?;
    world.get_resource::<CardGames>().and_then(|cg| {
        cg.state
            .sessions
            .iter()
            .find(|s| s.participants.iter().any(|p| p.sim == sim && p.seated))
            .map(|s| s.table)
    })
}

pub(crate) fn seated_chair(world: &World, person: Entity) -> Option<Entity> {
    let sim = world.get::<SimId>(person).copied()?;
    let chair = world.get_resource::<CardGames>().and_then(|cg| {
        cg.state
            .sessions
            .iter()
            .flat_map(|s| s.participants.iter())
            .find(|p| p.sim == sim && p.seated)
            .map(|p| p.chair)
    })?;
    dining::entity(world, chair)
}

pub(crate) fn remaining_ticks_for(world: &World, person: Entity) -> Option<u32> {
    let sim = world.get::<SimId>(person).copied()?;
    let now = world.resource::<SimClock>().tick;
    world.get_resource::<CardGames>().and_then(|cg| {
        cg.state
            .sessions
            .iter()
            .find(|s| s.participants.iter().any(|p| p.sim == sim))
            .map(|s| s.end_tick.saturating_sub(now) as u32)
    })
}

pub(crate) fn uses_object(world: &World, object: u32) -> bool {
    world
        .get_resource::<CardGames>()
        .is_some_and(|cg| cg.uses_object(object))
}

pub(crate) fn uses_chair(world: &World, chair: u32) -> bool {
    world
        .get_resource::<CardGames>()
        .is_some_and(|cg| cg.uses_chair(chair))
}

pub(crate) fn endpoint_available(world: &World, candidate: EndpointUse, historical: bool) -> bool {
    let Some(cg) = world.get_resource::<CardGames>() else {
        return true;
    };
    for (sim, _, endpoint) in cg.active_claims() {
        let Some(owner) = living_entity(world, sim.0) else {
            continue;
        };
        if crate::seating::endpoints_conflict(
            candidate,
            EndpointUse {
                owner,
                endpoint,
                kind: UseKind::TableSeat,
            },
            historical,
        ) {
            return false;
        }
    }
    true
}

fn dining_claims_chair(world: &World, chair: u32, table: u32, setting: u8) -> bool {
    dining_claims_chair_excluding(world, chair, table, setting, &[])
}

fn dining_claims_chair_excluding(
    world: &World,
    chair: u32,
    _table: u32,
    _setting: u8,
    releasable: &[Entity],
) -> bool {
    let Some(dining) = world.get_resource::<SavedDining>() else {
        return false;
    };
    dining.diners.iter().any(|d| {
        (d.chair == Some(chair) || d.station == chair)
            && dining::entity(world, d.person).is_none_or(|owner| !releasable.contains(&owner))
    })
}

fn dining_claims_endpoint(world: &World, endpoint: (i32, i32)) -> bool {
    dining_claims_endpoint_excluding(world, endpoint, &[])
}

fn dining_claims_endpoint_excluding(
    world: &World,
    endpoint: (i32, i32),
    releasable: &[Entity],
) -> bool {
    world.get_resource::<SavedDining>().is_some_and(|dining| {
        dining.diners.iter().any(|d| {
            d.endpoint == endpoint
                && dining::entity(world, d.person).is_none_or(|owner| !releasable.contains(&owner))
        })
    })
}

fn object_claimed_outside(world: &World, chair: Entity, releasable: &[Entity]) -> bool {
    if uses_object(world, chair.index_u32())
        || crate::gatherings::uses_object(world, chair.index_u32())
    {
        return true;
    }
    if world
        .try_query::<(Entity, &PhysicalClaim)>()
        .is_some_and(|mut q| {
            q.iter(world).any(|(owner, c)| {
                (c.furniture == chair || c.target.object == chair) && !releasable.contains(&owner)
            })
        })
    {
        return true;
    }
    if world.get_resource::<SavedDining>().is_some_and(|s| {
        s.diners.iter().any(|d| {
            (d.station == chair.index_u32() || d.chair == Some(chair.index_u32()))
                && dining::entity(world, d.person).is_none_or(|owner| !releasable.contains(&owner))
        })
    }) {
        return true;
    }
    false
}

fn chair_reserved_outside(world: &World, chair: Entity, releasable: &[Entity]) -> bool {
    if world.get::<Reserved>(chair).is_none() {
        return false;
    }
    if releasable.is_empty() {
        return true;
    }
    let targeted_outside = world.try_query::<(Entity, &Target)>().is_some_and(|mut q| {
        q.iter(world)
            .any(|(owner, t)| t.object == chair && !releasable.contains(&owner))
    });
    if targeted_outside {
        return true;
    }
    // Preserve manual or external Reserved markers when no releasable person holds this chair.
    let owned_inside = world.try_query::<(Entity, &Target)>().is_some_and(|mut q| {
        q.iter(world)
            .any(|(owner, t)| t.object == chair && releasable.contains(&owner))
    }) || world
        .try_query::<(Entity, &PhysicalClaim)>()
        .is_some_and(|mut q| {
            q.iter(world)
                .any(|(owner, c)| c.furniture == chair && releasable.contains(&owner))
        });
    !owned_inside
}

fn chair_free_for_cards(
    world: &World,
    table: Entity,
    chair: Entity,
    setting: u8,
    releasable: &[Entity],
) -> bool {
    if chair_reserved_outside(world, chair, releasable)
        || (if releasable.is_empty() {
            seating_object_in_use(world, chair.index_u32())
        } else {
            object_claimed_outside(world, chair, releasable)
        })
        || dining_claims_chair_excluding(
            world,
            chair.index_u32(),
            table.index_u32(),
            setting,
            releasable,
        )
        || !dining::dirty_at(world, table.index_u32(), setting).is_empty()
    {
        return false;
    }
    true
}

fn endpoint_available_for_cards(
    world: &World,
    candidate: EndpointUse,
    historical: bool,
    releasable: &[Entity],
) -> bool {
    if releasable.is_empty() {
        return seating_endpoint_available(world, candidate);
    }
    let dining_ok = world.get_resource::<SavedDining>().is_none_or(|state| {
        state
            .diners
            .iter()
            .filter_map(|d| crate::seating::endpoint_use(world, d))
            .filter(|known| !releasable.contains(&known.owner))
            .all(|known| !crate::seating::endpoints_conflict(candidate, known, historical))
    });
    let reading_ok = world
        .try_query::<(Entity, &crate::reading::ReadingJourney)>()
        .is_none_or(|mut q| {
            q.iter(world)
                .filter(|(owner, _)| !releasable.contains(owner))
                .flat_map(|(owner, j)| crate::reading::endpoints(owner, j))
                .all(|known| !crate::seating::endpoints_conflict(candidate, known, historical))
        });
    dining_ok
        && endpoint_available(world, candidate, historical)
        && crate::gatherings::endpoint_available(world, candidate, historical)
        && reading_ok
}

fn choose_endpoint_for_person(
    world: &World,
    person: Entity,
    table: Entity,
    chair: Entity,
    setting: u8,
    taken_endpoints: &[(i32, i32)],
    releasable: &[Entity],
) -> Option<(i32, i32)> {
    if !chair_free_for_cards(world, table, chair, setting, releasable) {
        return None;
    }
    let pos = world.get::<Position>(person)?;
    let from = (pos.x.round() as i32, pos.y.round() as i32);
    let grid = world.resource::<TileGrid>();
    let historical = terri_data::is_pre_books_pack(world.resource::<Content>().0);
    let mut best: Option<(usize, (i32, i32))> = None;
    let mut approaches = vec![];
    for (c, s, pts) in dining::table_chairs_with_settings(world, table) {
        if c == chair && s == setting {
            approaches = pts;
            break;
        }
    }
    for ep in approaches {
        if !grid.is_walkable(ep.0, ep.1)
            || taken_endpoints.contains(&ep)
            || dining_claims_endpoint_excluding(world, ep, releasable)
            || !endpoint_available_for_cards(
                world,
                EndpointUse {
                    owner: person,
                    endpoint: ep,
                    kind: UseKind::TableSeat,
                },
                historical,
                releasable,
            )
        {
            continue;
        }
        if let Some(steps) = grid
            .find_path(from, ep)
            .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
        {
            let len = steps.len();
            if best.is_none_or(|(b_len, b_ep)| (len, ep) < (b_len, b_ep)) {
                best = Some((len, ep));
            }
        }
    }
    best.map(|(_, ep)| ep)
}

fn next_shift_tick(world: &World, person: Entity) -> Option<u64> {
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    shifts::next_start(world, pack, person, now, 7).map(|(start, _)| start)
}

fn currently_working(world: &World, person: Entity) -> bool {
    physically_away(world, person)
        || manual_work_trip(world, person)
        || (open_shift(world, person).is_some() && !home_sick(world, person))
}

fn has_cheat_distrust(world: &World, a: SimId, b: SimId) -> Option<&SavedCheatDistrust> {
    let cg = world.get_resource::<CardGames>()?;
    cg.state.distrust.iter().find(|row| {
        if !((row.witness == a && row.cheater == b) || (row.witness == b && row.cheater == a)) {
            return false;
        }
        let Some(witness_entity) = living_entity(world, row.witness.0) else {
            return false;
        };
        let feeling = world
            .get::<Relationships>(witness_entity)
            .map_or(0.0, |r| r.feeling(row.cheater));
        feeling < TRUST_RECOVERY_FEELING
    })
}

fn interaction_is_non_interruptible(
    pack: &terri_data::ContentPack,
    object_def: terri_data::ObjectDefId,
    interaction: u32,
    has_journey: bool,
) -> bool {
    let Some(definition) = pack.objects.get(object_def.0 as usize) else {
        return true;
    };
    let Some(action) = definition.interactions.get(interaction as usize) else {
        return true;
    };
    if (action.book_reading && !has_journey) || crate::pool::is_swimming(action) {
        return true;
    }
    matches!(
        action.activity,
        Some(
            terri_data::CompiledActivity::Eating
                | terri_data::CompiledActivity::Sleeping
                | terri_data::CompiledActivity::Showering
                | terri_data::CompiledActivity::UsingToilet
                | terri_data::CompiledActivity::WashingHands
                | terri_data::CompiledActivity::WashingDishes
                | terri_data::CompiledActivity::Bathing
                | terri_data::CompiledActivity::GettingIngredients
                | terri_data::CompiledActivity::PreparingFood
                | terri_data::CompiledActivity::Cooking
        )
    )
}

fn eating_is_non_interruptible(
    pack: &terri_data::ContentPack,
    eating: &Eating,
    has_journey: bool,
) -> bool {
    interaction_is_non_interruptible(pack, eating.object, eating.interaction, has_journey)
}

pub(crate) fn social_is_non_interruptible(
    world: &World,
    initiator: Entity,
    interaction: u32,
) -> bool {
    let pack = world.resource::<Content>().0;
    let is_fight = pack
        .social
        .get(interaction as usize)
        .is_some_and(crate::fights::is_fight);
    is_fight || crate::social_episode::request_order_id(world, initiator).is_some()
}

pub(crate) fn social_busy_for_invite(world: &World, person: Entity, autonomous: bool) -> bool {
    if let Some(social) = world.get::<Socialising>(person) {
        if autonomous || social_is_non_interruptible(world, person, social.interaction) {
            return true;
        }
    }
    if crate::social_episode::has_non_interruptible_request(world, person)
        || (autonomous && crate::social_episode::has_talking_request(world, person))
    {
        return true;
    }
    if let Some(episodes) = world.get_resource::<crate::social_episode::SocialEpisodes>() {
        let blocks_exec = |exec: &crate::social_episode::Execution| {
            !crate::social_episode::is_casual(world, exec.interaction)
                || !matches!(
                    exec.owner,
                    crate::social_episode::ExecutionOwner::Autonomous
                )
                || (autonomous && exec.phase == crate::social_episode::ExecutionPhase::Running)
        };
        if episodes.executions.get(&person).is_some_and(blocks_exec)
            || episodes
                .executions
                .values()
                .any(|exec| exec.recipient == person && blocks_exec(exec))
        {
            return true;
        }
    }
    let mut has_casual_partner = false;
    if let Some(mut query) = world.try_query::<(Entity, &Socialising)>() {
        for (initiator, social) in query.iter(world) {
            if social.partner == person {
                if autonomous || social_is_non_interruptible(world, initiator, social.interaction) {
                    return true;
                }
                has_casual_partner = true;
            }
        }
    }
    if world.get::<Reserved>(person).is_some() {
        let has_casual_incoming = (!autonomous && has_casual_partner)
            || crate::social_episode::has_casual_incoming_request(world, person, !autonomous)
            || world
                .get_resource::<crate::social_episode::SocialEpisodes>()
                .is_some_and(|ep| {
                    ep.executions.values().any(|exec| {
                        exec.recipient == person
                            && crate::social_episode::is_casual(world, exec.interaction)
                            && matches!(
                                exec.owner,
                                crate::social_episode::ExecutionOwner::Autonomous
                            )
                            && (!autonomous
                                || exec.phase != crate::social_episode::ExecutionPhase::Running)
                    })
                });
        if !has_casual_incoming {
            return true;
        }
    }
    false
}

fn interaction_is_solo_casual_leisure(
    pack: &terri_data::ContentPack,
    object_def: terri_data::ObjectDefId,
    interaction: u32,
) -> bool {
    let Some(definition) = pack.objects.get(object_def.0 as usize) else {
        return false;
    };
    let Some(action) = definition.interactions.get(interaction as usize) else {
        return false;
    };
    if action.book_reading || crate::pool::is_swimming(action) {
        return false;
    }
    action.id == "sit_properly"
        || matches!(
            action.activity,
            Some(
                terri_data::CompiledActivity::WatchingTv
                    | terri_data::CompiledActivity::ListeningRadio
                    | terri_data::CompiledActivity::Sitting
                    | terri_data::CompiledActivity::WatchingFish
                    | terri_data::CompiledActivity::Lounging
            )
        )
}

pub(crate) fn person_busy_for_cards(world: &World, person: Entity, autonomous: bool) -> bool {
    let pack = world.resource::<Content>().0;
    if crate::gatherings::is_eating_dinner(world, person)
        || crate::gatherings::is_visitor_leaving(world, person)
    {
        return true;
    }
    let has_orders = world
        .get::<IntentQueue>(person)
        .is_some_and(|q| !q.is_empty())
        || crate::player_actions::has_player_work(world, person);
    if autonomous {
        if has_orders
            || world.get::<StepWork>(person).is_some()
            || world.get::<ChainState>(person).is_some()
            || world.get::<terri_core::chores::ChoreWork>(person).is_some()
            || world.get::<crate::reading::PendingShift>(person).is_some()
            || world.get::<crate::pool::PoolEpisode>(person).is_some()
            || world.get::<crate::bath::BathEpisode>(person).is_some()
            || world
                .get::<crate::reading::ReadingJourney>(person)
                .is_some()
            || (world.get::<Path>(person).is_some()
                && world.get::<Wander>(person).is_none()
                && world.get::<Target>(person).is_none())
        {
            return true;
        }
        if let Some(eating) = world.get::<Eating>(person) {
            if !interaction_is_solo_casual_leisure(pack, eating.object, eating.interaction) {
                return true;
            }
        }
        if let Some(target) = world.get::<Target>(person) {
            if let Some(obj) = world.get::<SmartObject>(target.object) {
                if !interaction_is_solo_casual_leisure(pack, obj.0, target.interaction) {
                    return true;
                }
            } else if world.get::<Agent>(target.object).is_some() {
                if social_is_non_interruptible(world, person, target.interaction) {
                    return true;
                }
            } else {
                return true;
            }
        }
        return social_busy_for_invite(world, person, true);
    }
    if has_orders
        || world.get::<StepWork>(person).is_some()
        || world.get::<ChainState>(person).is_some()
        || world.get::<terri_core::chores::ChoreWork>(person).is_some()
        || world.get::<crate::reading::PendingShift>(person).is_some()
        || world.get::<crate::pool::PoolEpisode>(person).is_some()
        || world.get::<crate::bath::BathEpisode>(person).is_some()
    {
        return true;
    }
    let journey = world.get::<crate::reading::ReadingJourney>(person);
    if let Some(j) = journey {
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
    if let Some(eating) = world.get::<Eating>(person) {
        if eating_is_non_interruptible(pack, eating, journey.is_some()) {
            return true;
        }
    }
    if let Some(target) = world.get::<Target>(person) {
        if let Some(obj) = world.get::<SmartObject>(target.object) {
            if interaction_is_non_interruptible(pack, obj.0, target.interaction, journey.is_some())
            {
                return true;
            }
        } else if world.get::<Agent>(target.object).is_some()
            && social_is_non_interruptible(world, person, target.interaction)
        {
            return true;
        }
    }
    social_busy_for_invite(world, person, false)
}

fn person_decline_reason(
    world: &World,
    person: Entity,
    duration_ticks: Option<u16>,
    need_margin: f32,
    peers: &[SimId],
) -> Option<CardDeclineReason> {
    person_decline_reason_for(world, person, duration_ticks, need_margin, peers, true)
}

fn person_decline_reason_for(
    world: &World,
    person: Entity,
    duration_ticks: Option<u16>,
    need_margin: f32,
    peers: &[SimId],
    autonomous: bool,
) -> Option<CardDeclineReason> {
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let sim_id = world.get::<SimId>(person).copied()?;
    world.get::<Agent>(person)?;
    let needs = world.get::<Needs>(person)?;
    if currently_working(world, person) {
        return Some(CardDeclineReason::AtWork);
    }
    if is_participating(world, person) {
        return Some(CardDeclineReason::AlreadyPlaying);
    }
    if let Some(next_shift_tick) = next_shift_tick(world, person) {
        let required = u64::from(duration_ticks.unwrap_or_else(|| hour_ticks(world)))
            .saturating_add(SHIFT_TRAVEL_BUFFER_TICKS);
        if now.saturating_add(required) > next_shift_tick {
            return Some(CardDeclineReason::ShiftTooSoon { next_shift_tick });
        }
    }
    for &peer in peers {
        if peer == sim_id {
            continue;
        }
        if let Some(row) = has_cheat_distrust(world, sim_id, peer) {
            return Some(CardDeclineReason::RefusedCheat {
                witness: row.witness.0,
                cheater: row.cheater.0,
                method: row.method,
            });
        }
    }
    if crate::systems::circadian::is_asleep(pack, world.get::<Eating>(person)) {
        return Some(CardDeclineReason::Asleep);
    }
    let threshold = pack.tuning.mood_critical_need_level + need_margin;
    if CARD_BODILY_NEEDS
        .into_iter()
        .any(|n| needs.get(n) <= threshold)
    {
        return Some(CardDeclineReason::UrgentNeed);
    }
    if person_busy_for_cards(world, person, autonomous) {
        return Some(CardDeclineReason::Busy);
    }
    None
}

type SeatAssignment = (Entity, Entity, u8, (i32, i32));

fn free_table_chairs_releasing(
    world: &World,
    table: Entity,
    releasable: &[Entity],
) -> Vec<dining::DiningChairOption> {
    dining::table_chairs_with_settings(world, table)
        .into_iter()
        .filter(|(chair, setting, endpoints)| {
            chair_free_for_cards(world, table, *chair, *setting, releasable)
                && !endpoints.is_empty()
        })
        .collect()
}

fn assign_seats_releasing(
    world: &World,
    table: Entity,
    people: &[Entity],
    releasable: &[Entity],
) -> Option<Vec<SeatAssignment>> {
    let chairs = free_table_chairs_releasing(world, table, releasable);
    if chairs.len() < people.len() {
        return None;
    }
    let mut used_chairs: BTreeSet<Entity> = BTreeSet::new();
    let mut used_endpoints: Vec<(i32, i32)> = Vec::new();
    let mut assigned = Vec::with_capacity(people.len());
    for &person in people {
        let mut chosen: Option<(Entity, u8, (i32, i32))> = None;
        for (chair, setting, _) in &chairs {
            if used_chairs.contains(chair) {
                continue;
            }
            if let Some(ep) = choose_endpoint_for_person(
                world,
                person,
                table,
                *chair,
                *setting,
                &used_endpoints,
                releasable,
            ) {
                chosen = Some((*chair, *setting, ep));
                break;
            }
        }
        let (chair, setting, ep) = chosen?;
        used_chairs.insert(chair);
        used_endpoints.push(ep);
        assigned.push((person, chair, setting, ep));
    }
    Some(assigned)
}

fn release_interruptible_for_cards(world: &mut World, person: Entity) {
    if world
        .get::<crate::reading::ReadingJourney>(person)
        .is_some()
    {
        let _ = crate::reading::request_return(world, person);
    }
    if world.contains_resource::<crate::social_episode::SocialEpisodes>() {
        crate::social_episode::recipient_departing(world, person);
        crate::social_episode::interrupt_casual_for_card_game(world, person);
    }
    let casual_initiators: Vec<Entity> =
        world
            .try_query::<(Entity, &Socialising)>()
            .map_or_else(Vec::new, |mut q| {
                q.iter(world)
                    .filter(|(_, s)| s.partner == person)
                    .map(|(e, _)| e)
                    .collect()
            });
    for initiator in casual_initiators {
        let order = crate::social_episode::request_order_id(world, initiator);
        crate::social_conflicts::cancel_execution(world, initiator, order);
        if world
            .get::<Target>(initiator)
            .is_some_and(|t| t.object == person)
        {
            if let Some(target) = world.get::<Target>(initiator).copied() {
                crate::reservations::release_now(world, initiator, target);
            }
            world.entity_mut(initiator).remove::<(Target, Path)>();
        }
        world
            .entity_mut(initiator)
            .remove::<(Socialising, terri_core::ConversationVoice)>();
    }
    if world.get::<Socialising>(person).is_some() {
        let order = crate::social_episode::request_order_id(world, person);
        crate::social_conflicts::cancel_execution(world, person, order);
    }
    if let Some(target) = world.get::<Target>(person).copied() {
        crate::reservations::release_now(world, person, target);
    }
    let approachers: Vec<Entity> =
        world
            .try_query::<(Entity, &Target)>()
            .map_or_else(Vec::new, |mut q| {
                q.iter(world)
                    .filter(|(other, target)| {
                        *other != person
                            && target.object == person
                            && world.get::<Commuting>(*other).is_none()
                            && !crate::player_actions::has_player_work(world, *other)
                    })
                    .map(|(other, _)| other)
                    .collect()
            });
    for other in approachers {
        world.entity_mut(other).remove::<(Target, Path)>();
    }
    crate::seating::release(world, person.index_u32());
    world.entity_mut(person).remove::<(
        PhysicalClaim,
        Target,
        Path,
        Eating,
        Socialising,
        terri_core::ConversationVoice,
        terri_core::Fumbled,
        Reserved,
        Restless,
        Wander,
        Blocked,
    )>();
}

fn name_for_sim(world: &World, sim: SimId) -> String {
    living_entity(world, sim.0)
        .and_then(|e| world.get::<SimName>(e))
        .map_or_else(|| format!("Sim {}", sim.0), |n| n.0.clone())
}

fn describe_decline(world: &World, name: &str, reason: CardDeclineReason) -> String {
    match reason {
        CardDeclineReason::AtWork => format!("{name} is at work right now."),
        CardDeclineReason::ShiftTooSoon { .. } => {
            format!("{name} has a shift too soon for that game length.")
        }
        CardDeclineReason::AlreadyPlaying => format!("{name} is already in a card game."),
        CardDeclineReason::Asleep => format!("{name} is asleep."),
        CardDeclineReason::UrgentNeed => format!("{name} needs to tend to an urgent need first."),
        CardDeclineReason::Busy => format!("{name} is busy right now."),
        CardDeclineReason::RefusedCheat {
            witness, cheater, ..
        } => {
            let w_name = name_for_sim(world, SimId(witness));
            let c_name = name_for_sim(world, SimId(cheater));
            format!("{w_name} won't play with {c_name} after catching them cheating.")
        }
        CardDeclineReason::NoSeat => "Not enough free chairs at the table.".to_owned(),
        CardDeclineReason::TableBusy => {
            "This table already has a card game in progress.".to_owned()
        }
        CardDeclineReason::InvalidDuration => "Choose a 1, 2, or 3 hour card game.".to_owned(),
        CardDeclineReason::InvalidCount => "Pick 2 to 4 players for a card game.".to_owned(),
    }
}

fn start_session(
    world: &mut World,
    table: Entity,
    people: Vec<Entity>,
    duration_ticks: u16,
    autonomous: bool,
) -> Result<u64, CardDeclineReason> {
    if !dining::table_role(world, table) {
        return Err(CardDeclineReason::NoSeat);
    }
    let valid = valid_durations(world);
    if !valid.contains(&duration_ticks) {
        return Err(CardDeclineReason::InvalidDuration);
    }
    if !(MIN_PLAYERS..=MAX_PLAYERS).contains(&people.len()) {
        return Err(CardDeclineReason::InvalidCount);
    }
    if world.get_resource::<CardGames>().is_some_and(|cg| {
        cg.state
            .sessions
            .iter()
            .any(|s| s.table == table.index_u32())
    }) {
        return Err(CardDeclineReason::TableBusy);
    }
    let sim_ids: Vec<SimId> = people
        .iter()
        .map(|&e| world.get::<SimId>(e).copied())
        .collect::<Option<Vec<_>>>()
        .ok_or(CardDeclineReason::InvalidCount)?;
    let mut unique_check = sim_ids.clone();
    unique_check.sort_unstable();
    unique_check.dedup();
    if unique_check.len() != sim_ids.len() {
        return Err(CardDeclineReason::InvalidCount);
    }
    let margin = if autonomous { 15.0 } else { 0.0 };
    for (&person, &id) in people.iter().zip(&sim_ids) {
        if let Some(reason) = person_decline_reason_for(
            world,
            person,
            Some(duration_ticks),
            margin,
            &sim_ids,
            autonomous,
        ) {
            return Err(reason);
        }
        let _ = id;
    }
    struct PlannedSeat {
        person: Entity,
        chair: Entity,
        setting: u8,
        endpoint: (i32, i32),
        at_seat: bool,
        steps: Option<Vec<(i32, i32)>>,
    }

    let seats =
        assign_seats_releasing(world, table, &people, &people).ok_or(CardDeclineReason::NoSeat)?;
    let planned: Vec<PlannedSeat> = {
        let grid = world.resource::<TileGrid>();
        let mut out = Vec::with_capacity(seats.len());
        for (person, chair, setting, ep) in seats {
            let pos = world.get::<Position>(person).copied().expect("agent pos");
            let from = (pos.x.round() as i32, pos.y.round() as i32);
            let at_seat = from == ep;
            let steps = if at_seat {
                None
            } else {
                Some(
                    grid.find_path(from, ep)
                        .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
                        .ok_or(CardDeclineReason::NoSeat)?,
                )
            };
            out.push(PlannedSeat {
                person,
                chair,
                setting,
                endpoint: ep,
                at_seat,
                steps,
            });
        }
        out
    };
    for &person in &people {
        release_interruptible_for_cards(world, person);
    }
    let now = world.resource::<SimClock>().tick;
    let session_id = {
        let mut cg = world.get_resource_or_insert_with(CardGames::default);
        let id = cg.state.next_session_id;
        cg.state.next_session_id = cg.state.next_session_id.saturating_add(1);
        id
    };
    let mut saved_players = Vec::with_capacity(planned.len());
    for seat in planned {
        let sim = world.get::<SimId>(seat.person).copied().expect("validated");
        if let Some(steps) = seat.steps {
            world
                .entity_mut(seat.person)
                .remove::<Restless>()
                .remove::<Wander>()
                .remove::<Blocked>()
                .insert(Path { steps, cursor: 0 });
        } else {
            world
                .entity_mut(seat.person)
                .remove::<Restless>()
                .remove::<Wander>()
                .remove::<Blocked>()
                .remove::<Path>();
        }
        saved_players.push(SavedCardPlayer {
            sim,
            chair: seat.chair.index_u32(),
            setting: seat.setting,
            endpoint: seat.endpoint,
            seated: seat.at_seat,
            hands_won: 0,
            friendship_gained_milli: 0,
        });
    }
    let phase = if saved_players.iter().all(|p| p.seated) {
        SavedCardPhase::Playing
    } else {
        SavedCardPhase::Gathering
    };
    let session = SavedCardSession {
        session_id,
        table: table.index_u32(),
        host: sim_ids[0],
        phase,
        start_tick: now,
        end_tick: now.saturating_add(u64::from(duration_ticks)),
        planned_duration: duration_ticks,
        hand_number: 0,
        hand_progress_ticks: 0,
        dealer_index: 0,
        last_winner: None,
        participants: saved_players,
        last_reaction: None,
        cheat_attempted: false,
        resolved_cheat: None,
        autonomous,
    };
    world
        .get_resource_or_insert_with(CardGames::default)
        .state
        .sessions
        .push(session);
    Ok(session_id)
}

pub(crate) fn start_from_command(
    world: &mut World,
    host: u32,
    table: u32,
    guests: Vec<u32>,
    duration_ticks: u16,
) -> bool {
    let Some(host_entity) =
        dining::entity(world, host).filter(|e| world.get::<Agent>(*e).is_some())
    else {
        return false;
    };
    let Some(table_entity) = dining::entity(world, table) else {
        return false;
    };
    let mut people = vec![host_entity];
    let mut failed_guest_name: Option<String> = None;
    for guest_idx in guests {
        let Some(guest_entity) =
            dining::entity(world, guest_idx).filter(|e| world.get::<Agent>(*e).is_some())
        else {
            failed_guest_name = Some("That companion".to_owned());
            continue;
        };
        if !people.contains(&guest_entity) {
            people.push(guest_entity);
        }
    }
    if let Some(missing) = failed_guest_name {
        let mut cg = world.get_resource_or_insert_with(CardGames::default);
        cg.feedback = Some(format!("{missing} is no longer available."));
        return false;
    }
    match start_session(world, table_entity, people.clone(), duration_ticks, false) {
        Ok(_) => {
            if let Some(mut cg) = world.get_resource_mut::<CardGames>() {
                cg.feedback = None;
            }
            true
        }
        Err(reason) => {
            let subject_name = match reason {
                CardDeclineReason::RefusedCheat { witness, .. } => {
                    name_for_sim(world, SimId(witness))
                }
                _ => people
                    .iter()
                    .find_map(|&p| {
                        let sim_ids: Vec<_> = people
                            .iter()
                            .filter_map(|e| world.get::<SimId>(*e).copied())
                            .collect();
                        person_decline_reason_for(
                            world,
                            p,
                            Some(duration_ticks),
                            0.0,
                            &sim_ids,
                            false,
                        )
                        .and_then(|_| world.get::<SimName>(p).map(|n| n.0.clone()))
                    })
                    .unwrap_or_else(|| "Player".to_owned()),
            };
            let msg = describe_decline(world, &subject_name, reason);
            let mut cg = world.get_resource_or_insert_with(CardGames::default);
            cg.feedback = Some(msg);
            false
        }
    }
}

fn clear_gathering_path(world: &mut World, person: Entity) {
    if world.get::<Target>(person).is_none()
        && world.get::<ChainState>(person).is_none()
        && world.get::<Wander>(person).is_none()
        && world
            .get::<crate::reading::ReadingJourney>(person)
            .is_none()
    {
        world.entity_mut(person).remove::<Path>();
    }
}

pub(crate) fn end_from_command(world: &mut World, session_id: u64) -> bool {
    let removed = {
        let Some(mut cg) = world.get_resource_mut::<CardGames>() else {
            return false;
        };
        let Some(pos) = cg
            .state
            .sessions
            .iter()
            .position(|s| s.session_id == session_id)
        else {
            return false;
        };
        cg.state.sessions.remove(pos)
    };
    let now = world.resource::<SimClock>().tick;
    if removed.autonomous {
        if let Some(mut cg) = world.get_resource_mut::<CardGames>() {
            cg.state.last_auto_end_tick = now;
        }
    }
    for p in removed.participants {
        if let Some(entity) = living_entity(world, p.sim.0) {
            if !p.seated {
                clear_gathering_path(world, entity);
            }
        }
    }
    true
}

/// Remove `sim` from any active card-game session cleanly without clearing
/// cheat distrust records (used for departing visitors as well as deaths).
pub(crate) fn leave_session(world: &mut World, entity: Entity) {
    let Some(sim) = world.get::<SimId>(entity).copied() else {
        return;
    };
    remove_sim_from_sessions(world, sim);
}

fn reconcile_remaining_participants(session: &mut SavedCardSession) {
    session.dealer_index = (session.dealer_index as usize % session.participants.len()) as u8;
    if !session.participants.iter().any(|p| p.sim == session.host) {
        session.host = session.participants[0].sim;
    }
    if session
        .last_winner
        .is_some_and(|winner| !session.participants.iter().any(|p| p.sim == winner))
    {
        session.last_winner = None;
    }
}

fn remove_sim_from_sessions(world: &mut World, sim: SimId) {
    let now = world.resource::<SimClock>().tick;
    let Some(mut cg) = world.get_resource_mut::<CardGames>() else {
        return;
    };
    let mut dropped_sessions = Vec::new();
    let mut idx = 0;
    while idx < cg.state.sessions.len() {
        let session = &mut cg.state.sessions[idx];
        session.participants.retain(|p| p.sim != sim);
        if session.participants.len() < MIN_PLAYERS {
            dropped_sessions.push(cg.state.sessions.remove(idx));
        } else {
            reconcile_remaining_participants(session);
            idx += 1;
        }
    }
    if dropped_sessions.iter().any(|s| s.autonomous) {
        cg.state.last_auto_end_tick = now;
    }
    for session in dropped_sessions {
        for p in session.participants {
            if !p.seated {
                if let Some(entity) = living_entity(world, p.sim.0) {
                    clear_gathering_path(world, entity);
                }
            }
        }
    }
}

pub(crate) fn forget_person(world: &mut World, dead: Entity) {
    let Some(sim) = world.get::<SimId>(dead).copied() else {
        return;
    };
    if let Some(mut cg) = world.get_resource_mut::<CardGames>() {
        cg.state
            .distrust
            .retain(|d| d.witness != sim && d.cheater != sim);
    }
    remove_sim_from_sessions(world, sim);
}

fn should_leave_session(world: &World, person: Entity, table: Entity, p: &SavedCardPlayer) -> bool {
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let Some(needs) = world.get::<Needs>(person) else {
        return true;
    };
    let Some(chair_entity) = dining::entity(world, p.chair) else {
        return true;
    };
    if dining::setting_for(world, table, chair_entity).is_none()
        || !dining::chair_contact(world, chair_entity, p.endpoint)
        || world.get::<Reserved>(chair_entity).is_some()
        || world
            .try_query::<&PhysicalClaim>()
            .is_some_and(|mut q| q.iter(world).any(|c| c.furniture == chair_entity))
        || dining_claims_chair(world, p.chair, table.index_u32(), p.setting)
        || crate::gatherings::uses_chair(world, p.chair)
        || crate::gatherings::is_eating_dinner(world, person)
        || !dining::dirty_at(world, table.index_u32(), p.setting).is_empty()
    {
        return true;
    }
    let has_orders = world
        .get::<IntentQueue>(person)
        .is_some_and(|q| !q.is_empty())
        || crate::player_actions::has_player_work(world, person);
    if has_orders
        || world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
        || world.get::<Eating>(person).is_some()
        || world.get::<StepWork>(person).is_some()
        || world.get::<ChainState>(person).is_some()
        || world
            .get::<crate::reading::ReadingJourney>(person)
            .is_some()
        || world.get::<crate::reading::PendingShift>(person).is_some()
        || world.get::<terri_core::chores::ChoreWork>(person).is_some()
        || world.get::<Socialising>(person).is_some()
        || world.get::<Target>(person).is_some()
        || world.get::<Reserved>(person).is_some()
        || (open_shift(world, person).is_some() && !home_sick(world, person))
        || manual_work_trip(world, person)
    {
        return true;
    }
    if CARD_BODILY_NEEDS
        .into_iter()
        .any(|n| needs.get(n) <= pack.tuning.mood_critical_need_level)
    {
        return true;
    }
    if next_shift_tick(world, person)
        .is_some_and(|start| now.saturating_add(SHIFT_TRAVEL_BUFFER_TICKS) >= start)
    {
        return true;
    }
    false
}

/// Geometry and seating-claim reconciliation for Build confirmation: drops
/// participants or sessions whose table, chair contact, or endpoint claims no
/// longer pass `validate_live`, and re-paths unseated walkers whose route was
/// invalidated by `world_geometry::revalidate_routes`.
pub(crate) fn reconcile_runtime(world: &mut World) {
    if !world.contains_resource::<CardGames>() {
        return;
    }
    let sessions = world.resource::<CardGames>().state.sessions.clone();
    if sessions.is_empty() {
        return;
    }
    let historical = terri_data::is_pre_books_pack(world.resource::<Content>().0);
    let mut all_tables = BTreeSet::new();
    let mut all_sims = BTreeSet::new();
    let mut all_chairs = BTreeSet::new();
    let mut kept_sessions = Vec::with_capacity(sessions.len());
    let mut clear_paths: Vec<Entity> = Vec::new();
    let mut insert_paths: Vec<(Entity, Path)> = Vec::new();

    for mut session in sessions {
        let valid_table = all_tables.insert(session.table)
            && dining::entity(world, session.table).is_some_and(|t| dining::table_role(world, t));
        let Some(table_entity) = valid_table
            .then(|| dining::entity(world, session.table))
            .flatten()
        else {
            for p in session.participants {
                if !p.seated {
                    if let Some(person) = living_entity(world, p.sim.0) {
                        clear_paths.push(person);
                    }
                }
            }
            continue;
        };

        let mut remaining: Vec<SavedCardPlayer> = Vec::with_capacity(session.participants.len());
        let mut departing = Vec::new();
        for p in session.participants.drain(..) {
            let Some(person) = living_entity(world, p.sim.0) else {
                continue;
            };
            let Some(chair_entity) = dining::entity(world, p.chair) else {
                departing.push((person, p.seated));
                continue;
            };
            let grid = world.resource::<TileGrid>();
            let geometry_ok = dining::setting_for(world, table_entity, chair_entity)
                .is_some_and(|(setting, _)| setting == p.setting)
                && grid.is_walkable(p.endpoint.0, p.endpoint.1)
                && dining::chair_contact(world, chair_entity, p.endpoint)
                && world.get::<Reserved>(chair_entity).is_none()
                && !world
                    .try_query::<&PhysicalClaim>()
                    .is_some_and(|mut q| q.iter(world).any(|c| c.furniture == chair_entity))
                && !dining_claims_chair(world, p.chair, session.table, p.setting)
                && !dining_claims_endpoint(world, p.endpoint)
                && seating_endpoint_available(
                    world,
                    EndpointUse {
                        owner: person,
                        endpoint: p.endpoint,
                        kind: UseKind::TableSeat,
                    },
                )
                && !remaining.iter().any(|other| {
                    living_entity(world, other.sim.0).is_some_and(|other_person| {
                        crate::seating::endpoints_conflict(
                            EndpointUse {
                                owner: person,
                                endpoint: p.endpoint,
                                kind: UseKind::TableSeat,
                            },
                            EndpointUse {
                                owner: other_person,
                                endpoint: other.endpoint,
                                kind: UseKind::TableSeat,
                            },
                            historical,
                        )
                    })
                });
            if !geometry_ok || !all_sims.insert(p.sim) || !all_chairs.insert(p.chair) {
                departing.push((person, p.seated));
                continue;
            }
            if !p.seated && world.get::<Path>(person).is_none() {
                let Some(pos) = world.get::<Position>(person).copied() else {
                    departing.push((person, false));
                    continue;
                };
                let from = (pos.x.round() as i32, pos.y.round() as i32);
                if from != p.endpoint {
                    let grid = world.resource::<TileGrid>();
                    if let Some(steps) = grid
                        .find_path(from, p.endpoint)
                        .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
                    {
                        insert_paths.push((person, Path { steps, cursor: 0 }));
                    } else {
                        departing.push((person, false));
                        continue;
                    }
                }
            }
            remaining.push(p);
        }

        if remaining.len() < MIN_PLAYERS {
            for (person, seated) in departing {
                if !seated {
                    clear_paths.push(person);
                }
            }
            for p in remaining {
                if !p.seated {
                    if let Some(person) = living_entity(world, p.sim.0) {
                        clear_paths.push(person);
                    }
                }
            }
            continue;
        }
        for (person, seated) in departing {
            if !seated {
                clear_paths.push(person);
            }
        }
        session.participants = remaining;
        reconcile_remaining_participants(&mut session);
        kept_sessions.push(session);
    }

    for (person, path) in insert_paths {
        world.entity_mut(person).insert(path);
    }
    for person in clear_paths {
        clear_gathering_path(world, person);
    }
    world.resource_mut::<CardGames>().state.sessions = kept_sessions;
}

pub(crate) fn maintain(world: &mut World) {
    if !world.contains_resource::<CardGames>() {
        return;
    }
    // Recover trust automatically once a witness's feeling reaches Warm (>= 0.10),
    // checking off-lot persistent neighborhood state when a visitor is at home.
    let recovered: Vec<(SimId, SimId)> = world
        .resource::<CardGames>()
        .state
        .distrust
        .iter()
        .filter_map(|row| {
            let feeling = living_entity(world, row.witness.0)
                .and_then(|entity| {
                    world
                        .get::<Relationships>(entity)
                        .map(|r| r.feeling(row.cheater))
                })
                .or_else(|| {
                    crate::neighborhood::is_neighbor(world, row.witness).then(|| {
                        crate::neighborhood::feeling_between(world, row.witness, row.cheater)
                    })
                });
            let Some(feeling) = feeling else {
                return Some((row.witness, row.cheater));
            };
            (feeling >= TRUST_RECOVERY_FEELING).then_some((row.witness, row.cheater))
        })
        .collect();
    if !recovered.is_empty() {
        world
            .resource_mut::<CardGames>()
            .state
            .distrust
            .retain(|row| !recovered.contains(&(row.witness, row.cheater)));
    }

    let now = world.resource::<SimClock>().tick;
    let sessions = world.resource::<CardGames>().state.sessions.clone();
    let mut kept_sessions = Vec::with_capacity(sessions.len());
    let mut auto_ended = false;
    let mut clear_paths: Vec<Entity> = Vec::new();
    let mut insert_paths: Vec<(Entity, Path)> = Vec::new();
    let mut clean_markers: Vec<Entity> = Vec::new();

    for mut session in sessions {
        let Some(table_entity) =
            dining::entity(world, session.table).filter(|t| dining::table_role(world, *t))
        else {
            if session.autonomous {
                auto_ended = true;
            }
            for p in session.participants {
                if !p.seated {
                    if let Some(e) = living_entity(world, p.sim.0) {
                        clear_paths.push(e);
                    }
                }
            }
            continue;
        };

        let mut remaining = Vec::with_capacity(session.participants.len());
        let mut departing = Vec::new();
        for mut p in session.participants.drain(..) {
            let Some(person) = living_entity(world, p.sim.0) else {
                continue;
            };
            if should_leave_session(world, person, table_entity, &p) {
                departing.push((person, p.seated));
                continue;
            }
            clean_markers.push(person);
            if !p.seated {
                let pos = world.get::<Position>(person).copied().expect("agent pos");
                let from = (pos.x.round() as i32, pos.y.round() as i32);
                if from == p.endpoint && world.get::<Path>(person).is_none() {
                    p.seated = true;
                } else if world.get::<Path>(person).is_none() {
                    if now >= session.start_tick.saturating_add(GATHER_TIMEOUT_TICKS) {
                        departing.push((person, false));
                        continue;
                    }
                    let grid = world.resource::<TileGrid>();
                    if let Some(steps) = grid
                        .find_path(from, p.endpoint)
                        .and_then(|s| grid.anchor_path((pos.x, pos.y), s))
                    {
                        insert_paths.push((person, Path { steps, cursor: 0 }));
                    } else {
                        departing.push((person, false));
                        continue;
                    }
                }
            }
            remaining.push(p);
        }

        if remaining.len() < MIN_PLAYERS {
            if session.autonomous {
                auto_ended = true;
            }
            for (person, seated) in departing {
                if !seated {
                    clear_paths.push(person);
                }
            }
            for p in remaining {
                if !p.seated {
                    if let Some(person) = living_entity(world, p.sim.0) {
                        clear_paths.push(person);
                    }
                }
            }
            continue;
        }
        for (person, seated) in departing {
            if !seated {
                clear_paths.push(person);
            }
        }
        session.participants = remaining;
        reconcile_remaining_participants(&mut session);
        if session.phase == SavedCardPhase::Gathering
            && session.participants.iter().all(|p| p.seated)
        {
            session.phase = SavedCardPhase::Playing;
        }
        kept_sessions.push(session);
    }

    for person in clean_markers {
        world
            .entity_mut(person)
            .remove::<Restless>()
            .remove::<Wander>()
            .remove::<Blocked>();
    }
    for (person, path) in insert_paths {
        world.entity_mut(person).insert(path);
    }
    for person in clear_paths {
        clear_gathering_path(world, person);
    }
    let mut cg = world.resource_mut::<CardGames>();
    cg.state.sessions = kept_sessions;
    if auto_ended {
        cg.state.last_auto_end_tick = now;
    }
}

pub(crate) fn maybe_start_autonomous(world: &mut World) {
    let now = world.resource::<SimClock>().tick;
    if now < AUTONOMOUS_START_MIN_TICK || !now.is_multiple_of(AUTONOMOUS_CHECK_INTERVAL) {
        return;
    }
    let day_ticks = u64::from(world.resource::<Content>().0.tuning.day_ticks).max(24);
    let tick_of_day = now % day_ticks;
    if tick_of_day < (day_ticks * 8) / 24 || tick_of_day > (day_ticks * 23) / 24 {
        return;
    }
    if let Some(cg) = world.get_resource::<CardGames>() {
        if !cg.state.sessions.is_empty()
            || (cg.state.last_auto_end_tick > 0
                && now.saturating_sub(cg.state.last_auto_end_tick) < AUTONOMOUS_COOLDOWN_TICKS)
        {
            return;
        }
    }

    let mut people: Vec<(Entity, SimId, Needs)> = world
        .query_filtered::<(Entity, &SimId, &Needs), (
            With<Agent>,
            Without<AtWork>,
            Without<Commuting>,
            Without<ChainState>,
        )>()
        .iter(world)
        .map(|(e, id, needs)| (e, *id, *needs))
        .collect();
    people.sort_by_key(|(_, id, needs)| {
        (
            (needs.get(NeedId::Social) * 100.0).round() as i32,
            (needs.get(NeedId::Fun) * 100.0).round() as i32,
            *id,
        )
    });

    let durations = valid_durations(world);
    let candidate_durations = [durations[1], durations[0]];
    let releasable_candidates: Vec<Entity> = people
        .iter()
        .filter(|&&(e, _, _)| {
            person_decline_reason(world, e, Some(durations[0]), 15.0, &[]).is_none()
        })
        .map(|&(e, _, _)| e)
        .collect();

    let mut tables: Vec<Entity> = world
        .query::<(Entity, &SmartObject)>()
        .iter(world)
        .filter(|(e, _)| dining::table_role(world, *e))
        .map(|(e, _)| e)
        .collect();
    tables.sort_by_key(|e| e.index_u32());

    let Some(table) = tables
        .into_iter()
        .max_by_key(|&t| {
            (
                free_table_chairs_releasing(world, t, &releasable_candidates).len(),
                std::cmp::Reverse(t.index_u32()),
            )
        })
        .filter(|&t| {
            free_table_chairs_releasing(world, t, &releasable_candidates).len() >= MIN_PLAYERS
        })
    else {
        return;
    };

    let max_seats = free_table_chairs_releasing(world, table, &releasable_candidates)
        .len()
        .min(MAX_PLAYERS);
    let mut chosen: Option<(Vec<Entity>, Vec<SimId>)> = None;
    for &(host_entity, host_id, ref needs) in &people {
        if world.get::<terri_core::Visitor>(host_entity).is_some() {
            continue;
        }
        if (needs.get(NeedId::Social) > 65.0 && needs.get(NeedId::Fun) > 50.0)
            || person_decline_reason(world, host_entity, Some(durations[0]), 15.0, &[]).is_some()
        {
            continue;
        }
        let mut chosen_entities = vec![host_entity];
        let mut chosen_ids = vec![host_id];
        for &(e, id, _) in &people {
            if e == host_entity || chosen_entities.len() >= max_seats {
                continue;
            }
            let mut group = chosen_ids.clone();
            group.push(id);
            let mut group_entities = chosen_entities.clone();
            group_entities.push(e);
            if person_decline_reason(world, e, Some(durations[0]), 15.0, &group).is_none()
                && assign_seats_releasing(world, table, &group_entities, &group_entities).is_some()
            {
                chosen_entities.push(e);
                chosen_ids.push(id);
            }
        }
        if chosen_entities.len() >= MIN_PLAYERS {
            chosen = Some((chosen_entities, chosen_ids));
            break;
        }
    }
    let Some((chosen_entities, chosen_ids)) = chosen else {
        return;
    };

    let duration = candidate_durations
        .into_iter()
        .find(|&dur| {
            chosen_entities
                .iter()
                .all(|&p| person_decline_reason(world, p, Some(dur), 15.0, &chosen_ids).is_none())
        })
        .unwrap_or(durations[0]);
    if !chosen_entities
        .iter()
        .all(|&p| person_decline_reason(world, p, Some(duration), 15.0, &chosen_ids).is_none())
    {
        return;
    }

    let roll = world
        .get_resource_or_insert_with(CardGames::default)
        .state
        .rng
        .next_f32();
    if roll >= AUTONOMOUS_START_CHANCE {
        return;
    }

    let _ = start_session(world, table, chosen_entities, duration, true);
}

fn participant_preferences(world: &World, person: Entity) -> compatibility::Preferences {
    let pack = world.resource::<Content>().0;
    compatibility::preferences(
        pack,
        world.get::<Personality>(person),
        world.get::<Traits>(person),
        world.get::<Hobbies>(person),
    )
}

fn cheat_witnessed_pair(session: &SavedCardSession, witness: SimId, cheater: SimId) -> bool {
    session.resolved_cheat.as_ref().is_some_and(|cheat| {
        cheat.cheater == cheater && cheat.witnesses.iter().any(|w| w.witness == witness)
    })
}

fn resolve_cheat(
    world: &mut World,
    session: &mut SavedCardSession,
    hand_len: u16,
) -> Option<SimId> {
    if session.cheat_attempted {
        return None;
    }
    let total_hands = (session.planned_duration / hand_len.max(1)).max(1);
    let min_hand = if total_hands <= 2 { 1 } else { 2 };
    if session.hand_number < min_hand || session.participants.len() < MIN_PLAYERS {
        return None;
    }
    let remaining_hands = f32::from(
        total_hands
            .saturating_sub(session.hand_number)
            .saturating_add(1),
    );

    let participants_snapshot: Vec<(SimId, Entity, f32)> = session
        .participants
        .iter()
        .filter(|p| p.seated)
        .filter_map(|p| {
            let e = living_entity(world, p.sim.0)?;
            let prob = honesty::of(world, e).session_cheat_probability() / remaining_hands;
            Some((p.sim, e, prob))
        })
        .collect();

    let mut chosen_cheater: Option<SimId> = None;
    {
        let mut cg = world.resource_mut::<CardGames>();
        for &(sim, _, prob) in &participants_snapshot {
            if cg.state.rng.next_f32() < prob {
                chosen_cheater = Some(sim);
                break;
            }
        }
    }
    let cheater = chosen_cheater?;
    session.cheat_attempted = true;

    let method = {
        let mut cg = world.resource_mut::<CardGames>();
        match cg.state.rng.range(3) {
            0 => SavedCheatMethod::ExtraCardInSleeve,
            1 => SavedCheatMethod::MarkedCard,
            _ => SavedCheatMethod::PalmedCard,
        }
    };

    let now = world.resource::<SimClock>().tick;
    let others: Vec<(SimId, Entity)> = participants_snapshot
        .iter()
        .filter(|(id, _, _)| *id != cheater)
        .map(|(id, e, _)| (*id, *e))
        .collect();

    let mut caught_ids = Vec::new();
    let mut missed = Vec::new();
    {
        let mut cg = world.resource_mut::<CardGames>();
        for &(other_id, other_entity) in &others {
            if cg.state.rng.next_f32() < BASE_WITNESS_DETECT_PROB {
                caught_ids.push((other_id, other_entity));
            } else {
                missed.push(other_id);
            }
        }
    }

    let mut witnesses = Vec::with_capacity(caught_ids.len());
    for (witness_id, witness_entity) in &caught_ids {
        let before = world
            .get::<Relationships>(*witness_entity)
            .map_or(0.0, |r| r.feeling(cheater));
        let delta = -(before + 0.32).clamp(0.55, 0.85);
        record_opinion_change(
            world,
            cheater.0,
            *witness_entity,
            delta,
            RelationshipCause::CardGameCheat,
        );
        let after = world
            .get::<Relationships>(*witness_entity)
            .map_or(0.0, |r| r.feeling(cheater));
        witnesses.push(SavedCheatWitness {
            witness: *witness_id,
            before_feeling: before,
            after_feeling: after,
        });
        if after < TRUST_RECOVERY_FEELING {
            let mut cg = world.resource_mut::<CardGames>();
            if let Some(existing) = cg
                .state
                .distrust
                .iter_mut()
                .find(|row| row.witness == *witness_id && row.cheater == cheater)
            {
                existing.incident_tick = now;
                existing.session_id = session.session_id;
                existing.method = method;
            } else {
                cg.state.distrust.push(SavedCheatDistrust {
                    witness: *witness_id,
                    cheater,
                    incident_tick: now,
                    session_id: session.session_id,
                    method,
                });
                cg.state
                    .distrust
                    .sort_by_key(|row| (row.witness, row.cheater));
            }
        }
    }

    let caught = !witnesses.is_empty();
    let hand_winner = if let Some(first_witness) = witnesses.first().map(|w| w.witness) {
        session.last_reaction = Some(SavedCardReaction {
            speaker: first_witness,
            target: cheater,
            kind: SavedCardReactionKind::CaughtCheating,
            tick: now,
        });
        first_witness
    } else {
        // Nobody spotted the cheat: cheater takes the hand and play continues.
        cheater
    };

    session.resolved_cheat = Some(SavedCheatEvent {
        hand_number: session.hand_number,
        tick: now,
        cheater,
        method,
        witnesses,
        missed,
        consequences_applied: caught,
    });

    Some(hand_winner)
}

fn complete_hand(world: &mut World, session: &mut SavedCardSession, hand_len: u16) {
    session.hand_number = session.hand_number.saturating_add(1);
    let now = world.resource::<SimClock>().tick;
    let seated_indices: Vec<usize> = session
        .participants
        .iter()
        .enumerate()
        .filter(|(_, p)| p.seated)
        .map(|(i, _)| i)
        .collect();
    if seated_indices.is_empty() {
        return;
    }

    let cheat_winner = resolve_cheat(world, session, hand_len);
    let winner_idx = if let Some(w_id) = cheat_winner {
        session
            .participants
            .iter()
            .position(|p| p.sim == w_id)
            .unwrap_or(seated_indices[0])
    } else {
        let pick = world
            .resource_mut::<CardGames>()
            .state
            .rng
            .range(seated_indices.len());
        seated_indices[pick]
    };

    let winner_id = session.participants[winner_idx].sim;
    session.participants[winner_idx].hands_won =
        session.participants[winner_idx].hands_won.saturating_add(1);
    session.last_winner = Some(winner_id);
    session.dealer_index = ((session.dealer_index as usize + 1) % session.participants.len()) as u8;

    let close_call = world.resource_mut::<CardGames>().state.rng.range(4) == 0;
    let cheated_caught_this_hand = session
        .resolved_cheat
        .as_ref()
        .is_some_and(|c| c.hand_number == session.hand_number && c.consequences_applied);
    if !cheated_caught_this_hand {
        let runner_up = session
            .participants
            .iter()
            .find(|p| p.sim != winner_id)
            .map_or(winner_id, |p| p.sim);
        session.last_reaction = Some(SavedCardReaction {
            speaker: winner_id,
            target: runner_up,
            kind: if close_call {
                SavedCardReactionKind::CloseCall
            } else {
                SavedCardReactionKind::HandWon
            },
            tick: now,
        });
    }

    // Warm friendship across every seated pair (including the loser), except from
    // a witness toward a caught cheater in the same session.
    let seated_people: Vec<(usize, SimId, Entity, compatibility::Preferences)> = session
        .participants
        .iter()
        .enumerate()
        .filter(|(_, p)| p.seated)
        .filter_map(|(idx, p)| {
            let e = living_entity(world, p.sim.0)?;
            Some((idx, p.sim, e, participant_preferences(world, e)))
        })
        .collect();

    for (idx, subject_id, subject_entity, subject_prefs) in &seated_people {
        let mut pair_deltas = 0.0_f32;
        let mut count = 0_u32;
        for (_, other_id, _, other_prefs) in &seated_people {
            if subject_id == other_id || cheat_witnessed_pair(session, *subject_id, *other_id) {
                continue;
            }
            let compat = compatibility::between(subject_prefs, other_prefs);
            let gain = FRIENDSHIP_PER_HAND * positive_scale(compat);
            let before = world
                .get::<Relationships>(*subject_entity)
                .map_or(0.0, |r| r.feeling(*other_id));
            record_opinion_change(
                world,
                other_id.0,
                *subject_entity,
                gain,
                RelationshipCause::CardGame,
            );
            let after = world
                .get::<Relationships>(*subject_entity)
                .map_or(before, |r| r.feeling(*other_id));
            pair_deltas += after - before;
            count += 1;
        }
        if count > 0 {
            let avg_milli = ((pair_deltas / count as f32) * 1000.0).round() as i32;
            session.participants[*idx].friendship_gained_milli = session.participants[*idx]
                .friendship_gained_milli
                .saturating_add(avg_milli);
        }
    }
}

pub(crate) fn tick(world: &mut World) {
    if !world.contains_resource::<CardGames>() {
        return;
    }
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let hand_len = hand_ticks(world);
    let sessions = world.resource::<CardGames>().state.sessions.clone();
    let mut kept = Vec::with_capacity(sessions.len());
    let mut auto_ended = false;
    let mut clear_paths = Vec::new();

    for mut session in sessions {
        if session.phase == SavedCardPhase::Playing {
            for p in &session.participants {
                if !p.seated {
                    continue;
                }
                if let Some(person) = living_entity(world, p.sim.0) {
                    let chair_comfort = dining::entity(world, p.chair)
                        .and_then(|c| world.get::<SmartObject>(c))
                        .map_or(0.0, |o| pack.object(o.0).seat_comfort_rate());
                    let personality = world.get::<Personality>(person);
                    let social_scale =
                        personality.map_or(1.0, |pers| pers.satisfaction[NeedId::Social.index()]);
                    let fun_scale =
                        personality.map_or(1.0, |pers| pers.satisfaction[NeedId::Fun.index()]);
                    let comfort_scale =
                        personality.map_or(1.0, |pers| pers.satisfaction[NeedId::Comfort.index()]);
                    if let Some(mut needs) = world.get_mut::<Needs>(person) {
                        for (id, delta) in [
                            (NeedId::Social, 0.55_f32 * social_scale),
                            (NeedId::Fun, 0.30_f32 * fun_scale),
                            (NeedId::Comfort, chair_comfort * comfort_scale),
                        ] {
                            needs.fill(id, delta);
                        }
                    }
                }
            }
            session.hand_progress_ticks = session.hand_progress_ticks.saturating_add(1);
            if session.hand_progress_ticks >= hand_len {
                session.hand_progress_ticks = 0;
                complete_hand(world, &mut session, hand_len);
            }
        }
        if now >= session.end_tick {
            if session.autonomous {
                auto_ended = true;
            }
            for p in session.participants {
                if !p.seated {
                    if let Some(e) = living_entity(world, p.sim.0) {
                        clear_paths.push(e);
                    }
                }
            }
            continue;
        }
        kept.push(session);
    }

    for person in clear_paths {
        clear_gathering_path(world, person);
    }
    let mut cg = world.resource_mut::<CardGames>();
    cg.state.sessions = kept;
    if auto_ended {
        cg.state.last_auto_end_tick = now;
    }
}

pub(crate) fn projection(world: &World, person: Entity) -> Option<SocketActionProjection> {
    let sim = world.get::<SimId>(person).copied()?;
    if world.get::<Path>(person).is_some()
        || world.get::<AtWork>(person).is_some()
        || world.get::<Commuting>(person).is_some()
    {
        return None;
    }
    let cg = world.get_resource::<CardGames>()?;
    let (_session, player) = cg
        .state
        .sessions
        .iter()
        .find_map(|s| s.participants.iter().find(|p| p.sim == sim).map(|p| (s, p)))?;
    if !player.seated {
        return None;
    }
    let chair = dining::entity(world, player.chair)?;
    let chair_pos = world.get::<Position>(chair)?;
    let pack = world.resource::<Content>().0;
    let chair_def = world.get::<SmartObject>(chair).map(|o| pack.object(o.0));
    let chair_facing = world.get::<ObjectFacing>(chair).map_or_else(
        || chair_def.map_or(terri_core::Facing::SouthEast, |d| d.base_facing),
        |f| f.0,
    );
    let axis = chair_facing.rotate_axis(0, 1);
    let facing = match axis {
        (1, 0) => 1,
        (-1, 0) => 2,
        (0, 1) => 3,
        _ => 4,
    };
    Some(SocketActionProjection {
        x: chair_pos.x,
        y: chair_pos.y,
        facing,
        target_entity: chair.index_u32(),
        visual_action: crate::render_buffer::visual_action::SIT,
        activity: crate::render_buffer::activity::PLAYING_CARDS,
    })
}

fn session_view(world: &World, s: &SavedCardSession) -> CardGameSessionView {
    let now = world.resource::<SimClock>().tick;
    let hand_total_ticks = hand_ticks(world);
    let participants: Vec<CardParticipantView> = s
        .participants
        .iter()
        .filter_map(|p| {
            let entity = living_entity(world, p.sim.0)?;
            Some(CardParticipantView {
                sim_id: p.sim.0,
                entity: entity.index_u32(),
                name: name_for_sim(world, p.sim),
                chair: p.chair,
                seated: p.seated,
                honesty: honesty::of(world, entity).value(),
                hands_won: p.hands_won,
                friendship_gained_milli: p.friendship_gained_milli,
            })
        })
        .collect();
    let dealer_sim_id = s
        .participants
        .get(s.dealer_index as usize)
        .map_or(s.host.0, |p| p.sim.0);
    let next_idx = if s.participants.is_empty() {
        0
    } else {
        (s.dealer_index as usize + 1) % s.participants.len()
    };
    let next_turn_sim_id = s.participants.get(next_idx).map_or(s.host.0, |p| p.sim.0);
    let resolved_cheat = s.resolved_cheat.as_ref().map(|c| CardCheatView {
        hand_number: c.hand_number,
        tick: c.tick,
        cheater_sim_id: c.cheater.0,
        cheater_name: name_for_sim(world, c.cheater),
        method: c.method,
        witnesses: c
            .witnesses
            .iter()
            .filter_map(|w| {
                let entity = living_entity(world, w.witness.0)?;
                Some(CardWitnessView {
                    sim_id: w.witness.0,
                    entity: entity.index_u32(),
                    name: name_for_sim(world, w.witness),
                    before_feeling: w.before_feeling,
                    after_feeling: w.after_feeling,
                })
            })
            .collect(),
        missed: c
            .missed
            .iter()
            .map(|id| (id.0, name_for_sim(world, *id)))
            .collect(),
    });
    CardGameSessionView {
        session_id: s.session_id,
        table: s.table,
        host_sim_id: s.host.0,
        phase: s.phase,
        start_tick: s.start_tick,
        end_tick: s.end_tick,
        remaining_ticks: s.end_tick.saturating_sub(now) as u16,
        planned_duration: s.planned_duration,
        hand_number: s.hand_number,
        hand_progress_ticks: s.hand_progress_ticks,
        hand_total_ticks,
        dealer_sim_id,
        next_turn_sim_id,
        last_winner_sim_id: s.last_winner.map(|id| id.0),
        autonomous: s.autonomous,
        participants,
        last_reaction: s.last_reaction.as_ref().map(|r| CardReactionView {
            speaker_sim_id: r.speaker.0,
            target_sim_id: r.target.0,
            kind: r.kind,
            tick: r.tick,
        }),
        resolved_cheat,
    }
}

pub(crate) fn setup_view(world: &World, host: u32, table: u32) -> Option<CardGameSetupView> {
    let host_entity = dining::entity(world, host).filter(|e| world.get::<Agent>(*e).is_some())?;
    let host_sim_id = world.get::<SimId>(host_entity).copied()?;
    let table_entity = dining::entity(world, table).filter(|e| dining::table_role(world, *e))?;
    let durations = valid_durations(world);
    let table_busy = world
        .get_resource::<CardGames>()
        .is_some_and(|cg| cg.state.sessions.iter().any(|s| s.table == table));
    let host_personal_reason = person_decline_reason_for(
        world,
        host_entity,
        Some(durations[0]),
        0.0,
        &[host_sim_id],
        false,
    );
    let mut people: Vec<(Entity, SimId, String)> = world
        .try_query_filtered::<(Entity, &SimId, &SimName), With<Agent>>()?
        .iter(world)
        .filter(|(e, _, _)| *e != host_entity)
        .map(|(e, id, name)| (e, *id, name.0.clone()))
        .collect();
    people.sort_by_key(|(_, id, _)| *id);
    let mut releasable = Vec::new();
    if host_personal_reason.is_none() {
        releasable.push(host_entity);
    }
    let companions: Vec<CardCompanionOption> = people
        .into_iter()
        .map(|(e, sim_id, name)| {
            let reason = person_decline_reason_for(
                world,
                e,
                Some(durations[0]),
                0.0,
                &[host_sim_id, sim_id],
                false,
            );
            if reason.is_none() {
                releasable.push(e);
            }
            CardCompanionOption {
                sim_id: sim_id.0,
                entity: e.index_u32(),
                name,
                honesty: honesty::of(world, e).value(),
                next_shift_tick: next_shift_tick(world, e),
                available: reason.is_none(),
                reason,
            }
        })
        .collect();
    let free_chairs = free_table_chairs_releasing(world, table_entity, &releasable)
        .len()
        .min(u8::MAX as usize) as u8;
    let host_reason = if table_busy {
        Some(CardDeclineReason::TableBusy)
    } else if let Some(reason) = host_personal_reason {
        Some(reason)
    } else if free_chairs < MIN_PLAYERS as u8 {
        Some(CardDeclineReason::NoSeat)
    } else {
        None
    };
    Some(CardGameSetupView {
        table,
        host,
        host_sim_id: host_sim_id.0,
        free_chairs,
        valid_durations: durations.to_vec(),
        companions,
        host_reason,
    })
}

pub(crate) fn active_views(world: &World) -> Vec<CardGameSessionView> {
    world
        .get_resource::<CardGames>()
        .map_or_else(Vec::new, |cg| {
            cg.state
                .sessions
                .iter()
                .map(|s| session_view(world, s))
                .collect()
        })
}

pub(crate) fn entity_view(world: &World, entity: u32) -> Option<CardGameSessionView> {
    let cg = world.get_resource::<CardGames>()?;
    if let Some(session) = cg.state.sessions.iter().find(|s| s.table == entity) {
        return Some(session_view(world, session));
    }
    let e = dining::entity(world, entity)?;
    let sim = world.get::<SimId>(e).copied()?;
    cg.state
        .sessions
        .iter()
        .find(|s| s.participants.iter().any(|p| p.sim == sim))
        .map(|s| session_view(world, s))
}

pub(crate) fn take_feedback(world: &mut World) -> Option<String> {
    world
        .get_resource_mut::<CardGames>()
        .and_then(|mut cg| cg.feedback.take())
}

pub(crate) fn snapshot(world: &World) -> Option<SavedCardGames> {
    world
        .get_resource::<CardGames>()
        .map(|cg| &cg.state)
        .filter(|s| *s != &SavedCardGames::default())
        .cloned()
}

pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    let Some(cg) = world.get_resource::<CardGames>() else {
        return Ok(());
    };
    let s = &cg.state;
    if s.next_session_id == 0 {
        return Err(SaveError::InvalidValue);
    }
    if s.sessions
        .windows(2)
        .any(|p| p[0].session_id >= p[1].session_id)
    {
        return Err(SaveError::InvalidValue);
    }
    if s.sessions
        .iter()
        .any(|sess| sess.session_id == 0 || sess.session_id >= s.next_session_id)
    {
        return Err(SaveError::InvalidValue);
    }
    let grid = world.resource::<TileGrid>();
    let historical = terri_data::is_pre_books_pack(world.resource::<Content>().0);
    let mut all_sims = BTreeSet::new();
    let mut all_chairs = BTreeSet::new();
    let mut all_tables = BTreeSet::new();
    for sess in &s.sessions {
        if !all_tables.insert(sess.table) {
            return Err(SaveError::InvalidValue);
        }
        let table = dining::entity(world, sess.table)
            .filter(|t| dining::table_role(world, *t))
            .ok_or(SaveError::InvalidValue)?;
        if !(MIN_PLAYERS..=MAX_PLAYERS).contains(&sess.participants.len())
            || sess.planned_duration == 0
            || usize::from(sess.dealer_index) >= sess.participants.len()
            || !sess.participants.iter().any(|p| p.sim == sess.host)
        {
            return Err(SaveError::InvalidValue);
        }
        if sess.phase == SavedCardPhase::Playing && sess.participants.iter().any(|p| !p.seated) {
            return Err(SaveError::InvalidValue);
        }
        if let Some(winner) = sess.last_winner {
            if !sess.participants.iter().any(|p| p.sim == winner) {
                return Err(SaveError::InvalidValue);
            }
        }
        if let Some(cheat) = &sess.resolved_cheat {
            if !sess.cheat_attempted {
                return Err(SaveError::InvalidValue);
            }
            for w in &cheat.witnesses {
                if w.witness == cheat.cheater
                    || !w.before_feeling.is_finite()
                    || !(-1.0..=1.0).contains(&w.before_feeling)
                    || !w.after_feeling.is_finite()
                    || !(-1.0..=1.0).contains(&w.after_feeling)
                {
                    return Err(SaveError::InvalidValue);
                }
            }
        }
        for (idx, p) in sess.participants.iter().enumerate() {
            if !all_sims.insert(p.sim) || !all_chairs.insert(p.chair) {
                return Err(SaveError::InvalidValue);
            }
            let person = living_entity(world, p.sim.0).ok_or(SaveError::InvalidEntityReference)?;
            let chair = dining::entity(world, p.chair).ok_or(SaveError::InvalidEntityReference)?;
            let Some((setting, _)) = dining::setting_for(world, table, chair) else {
                return Err(SaveError::InvalidValue);
            };
            if setting != p.setting
                || !grid.is_walkable(p.endpoint.0, p.endpoint.1)
                || !dining::chair_contact(world, chair, p.endpoint)
                || world.get::<Reserved>(chair).is_some()
                || world
                    .try_query::<&PhysicalClaim>()
                    .is_some_and(|mut q| q.iter(world).any(|c| c.furniture == chair))
                || dining_claims_chair(world, p.chair, sess.table, p.setting)
                || dining_claims_endpoint(world, p.endpoint)
                || !seating_endpoint_available(
                    world,
                    EndpointUse {
                        owner: person,
                        endpoint: p.endpoint,
                        kind: UseKind::TableSeat,
                    },
                )
            {
                return Err(SaveError::InvalidValue);
            }
            for other in &sess.participants[..idx] {
                if crate::seating::endpoints_conflict(
                    EndpointUse {
                        owner: person,
                        endpoint: p.endpoint,
                        kind: UseKind::TableSeat,
                    },
                    EndpointUse {
                        owner: living_entity(world, other.sim.0)
                            .ok_or(SaveError::InvalidEntityReference)?,
                        endpoint: other.endpoint,
                        kind: UseKind::TableSeat,
                    },
                    historical,
                ) {
                    return Err(SaveError::InvalidValue);
                }
            }
        }
    }
    if s.distrust
        .windows(2)
        .any(|p| (p[0].witness, p[0].cheater) >= (p[1].witness, p[1].cheater))
    {
        return Err(SaveError::InvalidValue);
    }
    let issued = world.resource::<SimIdAllocator>().issued();
    for d in &s.distrust {
        if d.witness == d.cheater || d.witness.0 >= issued || d.cheater.0 >= issued {
            return Err(SaveError::InvalidValue);
        }
    }
    Ok(())
}

pub(crate) fn restore(world: &mut World, saved: Option<SavedCardGames>) -> Result<(), SaveError> {
    let Some(saved) = saved else {
        world.remove_resource::<CardGames>();
        return Ok(());
    };
    world.insert_resource(CardGames {
        state: saved,
        feedback: None,
    });
    validate_live(world)
}

pub(crate) fn hash(world: &World, hasher: &mut FnvHasher) {
    let Some(state) = snapshot(world) else {
        return;
    };
    hasher.write_bytes(b"card-games-v1");
    hasher.write_u64(state.next_session_id);
    state.rng.hash_into(hasher);
    hasher.write_u64(state.last_auto_end_tick);
    hasher.write_u64(state.sessions.len() as u64);
    for s in state.sessions {
        hasher.write_u64(s.session_id);
        hasher.write_u64(u64::from(s.table));
        hasher.write_u64(u64::from(s.host.0));
        hasher.write_u64(match s.phase {
            SavedCardPhase::Gathering => 0,
            SavedCardPhase::Playing => 1,
        });
        hasher.write_u64(s.start_tick);
        hasher.write_u64(s.end_tick);
        hasher.write_u64(u64::from(s.planned_duration));
        hasher.write_u64(u64::from(s.hand_number));
        hasher.write_u64(u64::from(s.hand_progress_ticks));
        hasher.write_u64(u64::from(s.dealer_index));
        hasher.write_u64(s.last_winner.map_or(u64::MAX, |id| u64::from(id.0)));
        hasher.write_u64(u64::from(s.cheat_attempted));
        hasher.write_u64(u64::from(s.autonomous));
        hasher.write_u64(s.participants.len() as u64);
        for p in s.participants {
            hasher.write_u64(u64::from(p.sim.0));
            hasher.write_u64(u64::from(p.chair));
            hasher.write_u64(u64::from(p.setting));
            hasher.write_u64(p.endpoint.0 as i64 as u64);
            hasher.write_u64(p.endpoint.1 as i64 as u64);
            hasher.write_u64(u64::from(p.seated));
            hasher.write_u64(u64::from(p.hands_won));
            hasher.write_u64(p.friendship_gained_milli as i64 as u64);
        }
        if let Some(r) = s.last_reaction {
            hasher.write_u64(1);
            hasher.write_u64(u64::from(r.speaker.0));
            hasher.write_u64(u64::from(r.target.0));
            hasher.write_u64(u64::from(r.kind.code()));
            hasher.write_u64(r.tick);
        } else {
            hasher.write_u64(0);
        }
        if let Some(c) = s.resolved_cheat {
            hasher.write_u64(1);
            hasher.write_u64(u64::from(c.hand_number));
            hasher.write_u64(c.tick);
            hasher.write_u64(u64::from(c.cheater.0));
            hasher.write_u64(u64::from(c.method.code()));
            hasher.write_u64(u64::from(c.consequences_applied));
            hasher.write_u64(c.witnesses.len() as u64);
            for w in c.witnesses {
                hasher.write_u64(u64::from(w.witness.0));
                hasher.write_u64(u64::from(w.before_feeling.to_bits()));
                hasher.write_u64(u64::from(w.after_feeling.to_bits()));
            }
            hasher.write_u64(c.missed.len() as u64);
            for m in c.missed {
                hasher.write_u64(u64::from(m.0));
            }
        } else {
            hasher.write_u64(0);
        }
    }
    hasher.write_u64(state.distrust.len() as u64);
    for d in state.distrust {
        hasher.write_u64(u64::from(d.witness.0));
        hasher.write_u64(u64::from(d.cheater.0));
        hasher.write_u64(d.incident_tick);
        hasher.write_u64(d.session_id);
        hasher.write_u64(u64::from(d.method.code()));
    }
}

#[cfg(test)]
pub(crate) fn find_cheat_seed_on_seated<F>(sim: &mut crate::Sim, mut predicate: F) -> u64
where
    F: FnMut(&CardCheatView) -> bool,
{
    let world = sim.world_mut();
    let saved_session = world.resource::<CardGames>().state.sessions[0].clone();
    let hand_len = hand_ticks(world);
    let people: Vec<(SimId, Entity)> = world
        .query_filtered::<(&SimId, Entity), With<Agent>>()
        .iter(world)
        .map(|(id, e)| (*id, e))
        .collect();
    for seed in 1_u64..1_500 {
        for (self_id, e) in &people {
            let mut rel = world.get::<Relationships>(*e).cloned().unwrap_or_default();
            for (other_id, _) in &people {
                if other_id != self_id {
                    rel.set(*other_id, 0.35);
                }
            }
            world.entity_mut(*e).insert(rel);
        }
        {
            let mut cg = world.resource_mut::<CardGames>();
            cg.state.distrust.clear();
            cg.state.rng = terri_core::SimRng::from_seed(seed);
        }
        let mut trial = saved_session.clone();
        for _ in 0..2 {
            complete_hand(world, &mut trial, hand_len);
            if trial.resolved_cheat.is_some() {
                break;
            }
        }
        if let Some(cheat) = session_view(world, &trial).resolved_cheat {
            if predicate(&cheat) {
                return seed;
            }
        }
    }
    panic!("no deterministic seed satisfied cheat predicate");
}
