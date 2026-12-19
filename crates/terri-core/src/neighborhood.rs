//! Persistent neighborhood, multi-lot world topology, and social gathering
//! save and wire types (issue #396, ARCHITECTURE [D3]).
//!
//! Separated from the active lot's `SimRng` so neighborhood background stories
//! and gathering draws never perturb existing lot simulation determinism.

use crate::appearance::CharacterAppearanceV1;
use crate::{SavedPersonality, SavedTraitState, SimId, SimRng, NEED_COUNT};
use serde::{Deserialize, Serialize};

/// Isolated PRNG seed for neighborhood generation and hourly story updates.
pub const NEIGHBORHOOD_SEED: u64 = 0x4E45_4947_4842_4F52;

/// Isolated PRNG seed for social gatherings (invites, plus-ones, and outcomes).
pub const GATHERINGS_SEED: u64 = 0x4741_5448_4552_494E;

/// First stable `SimId` allocated to procedurally generated off-lot neighbors.
/// Kept disjoint from starter household residents and routine early move-ins
/// (`SimId(3..)`) until a neighbor is promoted onto the active lot.
pub const NEIGHBOR_SIM_ID_BASE: u32 = 10_000;

/// Upfront meal prep charge per planned diner (in cents: $9 per person).
pub const GATHERING_FOOD_CENTS_PER_DINER: i64 = 900;

/// Simulation tier for a lot or person across the future city hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WorldTier {
    /// Active lot currently loaded into the full ECS tick loop.
    SimulatedLot,
    /// Persistent neighbor household updated lightly at hourly boundaries.
    StoryNeighbor,
    /// Off-screen district or venue metadata carried for city growth.
    CityCatalog,
}

/// Stable identifier for any lot in the world catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LotId(pub u32);

/// Stable identifier for any household (player or neighbor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HouseholdId(pub u32);

/// Stable identifier for any workplace venue in the neighborhood or town.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WorkplaceId(pub u32);

/// Function of a lot inside the world graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LotKind {
    ActiveHousehold,
    NeighborResidence,
    Workplace,
    Park,
}

/// Metadata for a place in the neighborhood and future town/city expansion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLot {
    pub id: LotId,
    pub name: String,
    pub kind: LotKind,
    pub district: String,
    pub household_id: Option<HouseholdId>,
    pub workplace_id: Option<WorkplaceId>,
}

/// Persistent workplace venue connected to career paths and neighbor commutes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorkplace {
    pub id: WorkplaceId,
    pub name: String,
    pub career_path: String,
    pub lot_id: LotId,
}

/// Persistent neighbor household record living on its own residential lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedNeighborHousehold {
    pub id: HouseholdId,
    pub name: String,
    pub lot_id: LotId,
    pub funds_cents: i64,
    pub member_ids: Vec<SimId>,
}

/// Where a persistent sim currently resides in the world hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PersonLocation {
    ActiveLot,
    AtHome { lot: LotId },
    AtWork { workplace: WorkplaceId },
    AtPark { lot: LotId },
    VisitingLot { lot: LotId },
}

/// Recurring quirky habits generated for a minority of neighbors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NeighborHabitKind {
    CoasterKeeper,
    CupAligner,
    ChairPairer,
    DipBringer,
}

impl NeighborHabitKind {
    pub fn code(self) -> u8 {
        match self {
            Self::CoasterKeeper => 0,
            Self::CupAligner => 1,
            Self::ChairPairer => 2,
            Self::DipBringer => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CoasterKeeper => "Coaster keeper",
            Self::CupAligner => "Mug aligner",
            Self::ChairPairer => "Chair straightener",
            Self::DipBringer => "Homemade dip bringer",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::CoasterKeeper => "Slips a coaster under unattended mugs and brings extras back",
            Self::CupAligner => "Lines mugs and saucers up straight along counters",
            Self::ChairPairer => "Nudges pulled-out dining chairs flush with the table",
            Self::DipBringer => "Always turns up with a jar of herbed dip for the spread",
        }
    }

    pub fn action_text(self, sim_name: &str, count: u16) -> String {
        match self {
            Self::CoasterKeeper => {
                if count > 1 {
                    format!("{sim_name} brought a spare cork coaster again and slid it under a mug")
                } else {
                    format!("{sim_name} tucked a felt coaster under an unattended mug")
                }
            }
            Self::CupAligner => {
                if count > 1 {
                    format!(
                        "{sim_name} spotted a stray cup and lined it straight with the others along the counter"
                    )
                } else {
                    format!("{sim_name} lined every cup handle up neatly along the counter")
                }
            }
            Self::ChairPairer => {
                if count > 1 {
                    format!(
                        "{sim_name} noticed a dining chair sitting out of its pair and pushed it flush with the table"
                    )
                } else {
                    format!("{sim_name} squared all the dining chairs flush with the table")
                }
            }
            Self::DipBringer => {
                if count > 1 {
                    format!("{sim_name} brought another batch of garlic herb dip for the table")
                } else {
                    format!("{sim_name} set a bowl of homemade herb dip beside the plates")
                }
            }
        }
    }
}

/// Tracked instance of a neighbor's unusual habit and repeat-visit memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedNeighborHabit {
    pub kind: NeighborHabitKind,
    pub intensity: u8,
    pub triggered_count: u16,
}

/// Saved employment details for an off-lot persistent neighbor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedNeighborCareer {
    pub career_id: String,
    pub title: String,
    pub path_id: String,
    pub shift_id: String,
    pub shift_start_minute: u16,
    pub shift_end_minute: u16,
    pub workplace_id: WorkplaceId,
}

/// Complete persistent identity and lightweight story state for one neighbor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedNeighbor {
    pub sim: SimId,
    pub name: String,
    pub household_id: HouseholdId,
    pub home_lot: LotId,
    pub location: PersonLocation,
    pub appearance: CharacterAppearanceV1,
    pub traits: Vec<SavedTraitState>,
    pub hobbies: Vec<String>,
    pub personality: SavedPersonality,
    pub shyness: u8,
    pub honesty: u8,
    pub satisfaction: f32,
    pub needs: [f32; NEED_COUNT],
    pub career: Option<SavedNeighborCareer>,
    pub habits: Vec<SavedNeighborHabit>,
    /// Directed feelings toward other sims (`(other_sim_id, feeling)`), ascending.
    pub relationships: Vec<(u32, f32)>,
    /// Sorted unique `SimId`s this neighbor has already met.
    pub met_sims: Vec<u32>,
    pub last_story_summary: String,
}

/// Full neighborhood registry spanning lots, workplaces, households, and neighbors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedNeighborhood {
    pub initialized: bool,
    pub rng: SimRng,
    pub last_story_hour: u64,
    pub active_household_id: HouseholdId,
    pub active_lot_id: LotId,
    pub lots: Vec<SavedLot>,
    pub workplaces: Vec<SavedWorkplace>,
    pub households: Vec<SavedNeighborHousehold>,
    pub neighbors: Vec<SavedNeighbor>,
    /// Directed feelings from household residents toward neighbors
    /// (`(resident_sim_id, neighbor_sim_id, feeling)`), ascending by ID pair.
    pub resident_relationships: Vec<(u32, u32, f32)>,
    /// Kinship and partner ties among persistent off-lot neighbors.
    /// Kept separate from household `FamilyTies` so pre-promotion neighbor IDs
    /// never violate household `SimIdAllocator` validation.
    pub neighbor_family: crate::layout::FamilyTies,
}

impl Default for SavedNeighborhood {
    fn default() -> Self {
        Self {
            initialized: false,
            rng: SimRng::from_seed(NEIGHBORHOOD_SEED),
            last_story_hour: 0,
            active_household_id: HouseholdId(0),
            active_lot_id: LotId(0),
            lots: Vec::new(),
            workplaces: Vec::new(),
            households: Vec::new(),
            neighbors: Vec::new(),
            resident_relationships: Vec::new(),
            neighbor_family: crate::layout::FamilyTies::default(),
        }
    }
}

/// Lifecycle state of an active household get-together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GatheringPhase {
    Planned,
    Arriving,
    Active,
    DinnerCalled,
    WrappingUp,
    Ended,
}

impl GatheringPhase {
    pub fn code(self) -> u8 {
        match self {
            Self::Planned => 0,
            Self::Arriving => 1,
            Self::Active => 2,
            Self::DinnerCalled => 3,
            Self::WrappingUp => 4,
            Self::Ended => 5,
        }
    }

    pub fn is_live(self) -> bool {
        !matches!(self, Self::Ended)
    }
}

/// Attendance status of an invited guest in the current gathering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GatheringGuestStatus {
    Invited,
    Declined,
    EnRoute,
    OnLot,
    Departed,
}

impl GatheringGuestStatus {
    pub fn code(self) -> u8 {
        match self {
            Self::Invited => 0,
            Self::Declined => 1,
            Self::EnRoute => 2,
            Self::OnLot => 3,
            Self::Departed => 4,
        }
    }
}

/// Why an invited neighbor declined or could not attend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GatheringDeclineReason {
    None,
    WorkShiftConflict,
    CardCheatDistrust,
    Exhausted,
}

impl GatheringDeclineReason {
    pub fn code(self) -> u8 {
        match self {
            Self::None => 0,
            Self::WorkShiftConflict => 1,
            Self::CardCheatDistrust => 2,
            Self::Exhausted => 3,
        }
    }
}

/// Social motive guiding a visiting neighbor during a get-together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GuestGoalKind {
    TryHostsCooking,
    MeetSomeoneNew,
    CatchUpWithHost,
    BringUsualHabit,
}

impl GuestGoalKind {
    pub fn code(self) -> u8 {
        match self {
            Self::TryHostsCooking => 0,
            Self::MeetSomeoneNew => 1,
            Self::CatchUpWithHost => 2,
            Self::BringUsualHabit => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TryHostsCooking => "Hoping to try dinner",
            Self::MeetSomeoneNew => "Wants to meet someone new",
            Self::CatchUpWithHost => "Catching up with the host",
            Self::BringUsualHabit => "Tending to a familiar quirk",
        }
    }
}

/// Tracked guest entry inside a scheduled or running gathering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGatheringGuest {
    pub sim: SimId,
    pub plus_one_of: Option<SimId>,
    pub status: GatheringGuestStatus,
    pub decline_reason: GatheringDeclineReason,
    pub goal: GuestGoalKind,
    pub arrived_tick: Option<u64>,
    pub ate_dinner: bool,
    pub introduced_to_count: u8,
    pub habit_acted: bool,
}

/// Transient ECS visit record tying a promoted neighbor `SimId` to visit timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedOnLotVisitor {
    pub sim: SimId,
    pub entity_hint: Option<u32>,
    pub arrived_tick: u64,
    pub depart_after_tick: u64,
    pub leaving: bool,
}

/// Complete live state for an active or scheduled get-together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGathering {
    pub id: u64,
    pub title: String,
    pub host: SimId,
    pub phase: GatheringPhase,
    pub created_tick: u64,
    pub start_tick: u64,
    pub end_tick: u64,
    pub food_cost_cents: i64,
    pub dinner_called_tick: Option<u64>,
    pub dinners_served: u16,
    pub extra_dinners_served: u16,
    pub guests: Vec<SavedGatheringGuest>,
    pub activity_notes: Vec<String>,
}

/// Archived summary of a completed gathering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGatheringHistory {
    pub id: u64,
    pub host: SimId,
    pub ended_tick: u64,
    pub attendee_ids: Vec<SimId>,
    pub dinners_served: u16,
    pub introductions_made: u8,
}

/// Full gathering scheduler, active visit roster, and isolated RNG stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGatherings {
    pub next_id: u64,
    pub rng: SimRng,
    pub active: Option<SavedGathering>,
    pub on_lot_visitors: Vec<SavedOnLotVisitor>,
    pub history: Vec<SavedGatheringHistory>,
}

impl Default for SavedGatherings {
    fn default() -> Self {
        Self {
            next_id: 1,
            rng: SimRng::from_seed(GATHERINGS_SEED),
            active: None,
            on_lot_visitors: Vec::new(),
            history: Vec::new(),
        }
    }
}

/// Staged gathering command serialized beside its whole-queue position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedGatheringCommand {
    Schedule {
        host: u32,
        start_hour: u32,
        guest_sim_ids: Vec<u32>,
        include_plus_ones: Vec<u32>,
    },
    Introduce {
        actor: u32,
        guest_sim_id: u32,
        target_sim_id: u32,
    },
    CallDinner {
        actor: u32,
    },
    End {
        cancel: bool,
    },
}

/// Runtime state for physical gathering dinner seating/eating and autonomous timing (V42).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGatheringDiner {
    pub sim: SimId,
    pub chair: Option<u32>,
    pub table: Option<u32>,
    pub endpoint: (i32, i32),
    pub seated: bool,
    pub remaining_ticks: u16,
    pub total_ticks: u16,
    pub face_target: (i32, i32),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGatheringRuntime {
    pub diners: Vec<SavedGatheringDiner>,
    pub last_auto_start_tick: u64,
}

/// Compute dinner prep cost in cents for `diner_count` people.
pub fn gathering_food_cost_cents(diner_count: usize) -> i64 {
    (diner_count as i64) * GATHERING_FOOD_CENTS_PER_DINER
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gathering_cost_scales_at_nine_dollars_per_diner() {
        assert_eq!(gathering_food_cost_cents(0), 0);
        assert_eq!(gathering_food_cost_cents(5), 4500);
        assert_eq!(gathering_food_cost_cents(6), 5400);
    }

    #[test]
    fn neighborhood_and_gatherings_defaults_roundtrip_cleanly() {
        let neighborhood = SavedNeighborhood::default();
        let bytes = postcard::to_allocvec(&neighborhood).unwrap();
        let decoded: SavedNeighborhood = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, neighborhood);

        let gatherings = SavedGatherings::default();
        let g_bytes = postcard::to_allocvec(&gatherings).unwrap();
        let g_decoded: SavedGatherings = postcard::from_bytes(&g_bytes).unwrap();
        assert_eq!(g_decoded, gatherings);
    }
}
