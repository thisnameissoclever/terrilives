//! Persistent save and wire types for optional career shift minigames (issue #397).

use crate::SimId;
use serde::{Deserialize, Serialize};

/// Isolated deterministic seed so shift minigame rolls never consume household `SimRng`
/// or disturb ordinary shift outcomes (`Attendance` / `Careers`).
pub const CAREER_MINIGAMES_SEED: u64 = 0x4341_5245_4552_4D47;

/// Upper bound on retained settlement history entries in saves.
pub const MAX_RECENT_SETTLEMENTS: usize = 64;

/// Active optional shift minigame offer awaiting player acceptance, dismissal, or expiry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCareerOffer {
    pub offer_id: u64,
    pub sim: SimId,
    pub career: u32,
    pub shift_start_tick: u64,
    pub shift_end_tick: u64,
    pub offered_at_tick: u64,
    pub minigame_id: String,
    pub seed: u64,
    pub max_bonus_cents: i64,
}

/// Terminal disposition for one offered shift minigame opportunity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SavedHandledShiftStatus {
    Dismissed,
    Expired,
    Settled,
}

impl SavedHandledShiftStatus {
    pub fn code(self) -> u8 {
        match self {
            Self::Dismissed => 0,
            Self::Expired => 1,
            Self::Settled => 2,
        }
    }
}

/// Per-shift completion or dismissal tombstone preventing re-offers and double-pay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedHandledShift {
    pub sim: SimId,
    pub career: u32,
    pub shift_start_tick: u64,
    pub shift_end_tick: u64,
    pub offer_id: u64,
    pub status: SavedHandledShiftStatus,
    pub bonus_cents: i64,
    pub score: u16,
    pub max_score: u16,
    pub settled_tick: u64,
}

/// Persisted state for optional career minigames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCareerMinigames {
    pub offers_enabled: bool,
    pub active_offer: Option<SavedCareerOffer>,
    pub handled_shifts: Vec<SavedHandledShift>,
    pub recent_settlements: Vec<SavedHandledShift>,
}

impl Default for SavedCareerMinigames {
    fn default() -> Self {
        Self {
            offers_enabled: true,
            active_offer: None,
            handled_shifts: Vec::new(),
            recent_settlements: Vec::new(),
        }
    }
}

impl SavedCareerMinigames {
    /// True when nothing differs from an untouched household, allowing sparse hashing.
    pub fn is_pristine(&self) -> bool {
        self.offers_enabled
            && self.active_offer.is_none()
            && self.handled_shifts.is_empty()
            && self.recent_settlements.is_empty()
    }
}

/// Saved queued player command targeting the career minigame state (V41).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedCareerMinigameCommand {
    SetEnabled {
        enabled: bool,
    },
    Dismiss {
        offer_id: u64,
        expired: bool,
    },
    Settle {
        offer_id: u64,
        bonus_cents: i64,
        score: u16,
        max_score: u16,
    },
}
