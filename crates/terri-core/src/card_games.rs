//! Persistent save and wire types for autonomous household card games (issue #394).
use crate::{SimId, SimRng};
use serde::{Deserialize, Serialize};

/// Isolated PRNG seed for card-game draws so starting or skipping games never perturbs other systems.
pub const CARD_GAMES_SEED: u64 = 0x4341_5244_4741_4D45;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SavedCardPhase {
    Gathering,
    Playing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SavedCheatMethod {
    ExtraCardInSleeve,
    MarkedCard,
    PalmedCard,
}

impl SavedCheatMethod {
    pub fn code(self) -> u8 {
        match self {
            Self::ExtraCardInSleeve => 0,
            Self::MarkedCard => 1,
            Self::PalmedCard => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SavedCardReactionKind {
    HandWon,
    CloseCall,
    CaughtCheating,
}

impl SavedCardReactionKind {
    pub fn code(self) -> u8 {
        match self {
            Self::HandWon => 0,
            Self::CloseCall => 1,
            Self::CaughtCheating => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCardPlayer {
    pub sim: SimId,
    pub chair: u32,
    pub setting: u8,
    pub endpoint: (i32, i32),
    pub seated: bool,
    pub hands_won: u16,
    pub friendship_gained_milli: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCardReaction {
    pub speaker: SimId,
    pub target: SimId,
    pub kind: SavedCardReactionKind,
    pub tick: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedCheatWitness {
    pub witness: SimId,
    pub before_feeling: f32,
    pub after_feeling: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedCheatEvent {
    pub hand_number: u16,
    pub tick: u64,
    pub cheater: SimId,
    pub method: SavedCheatMethod,
    pub witnesses: Vec<SavedCheatWitness>,
    pub missed: Vec<SimId>,
    pub consequences_applied: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedCardSession {
    pub session_id: u64,
    pub table: u32,
    pub host: SimId,
    pub phase: SavedCardPhase,
    pub start_tick: u64,
    pub end_tick: u64,
    pub planned_duration: u16,
    pub hand_number: u16,
    pub hand_progress_ticks: u16,
    pub dealer_index: u8,
    pub last_winner: Option<SimId>,
    pub participants: Vec<SavedCardPlayer>,
    pub last_reaction: Option<SavedCardReaction>,
    pub cheat_attempted: bool,
    pub resolved_cheat: Option<SavedCheatEvent>,
    pub autonomous: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCheatDistrust {
    pub witness: SimId,
    pub cheater: SimId,
    pub incident_tick: u64,
    pub session_id: u64,
    pub method: SavedCheatMethod,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedCardCommand {
    Start {
        host: u32,
        table: u32,
        guests: Vec<u32>,
        duration_ticks: u16,
    },
    End {
        session_id: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedCardGames {
    pub next_session_id: u64,
    pub rng: SimRng,
    pub last_auto_end_tick: u64,
    pub sessions: Vec<SavedCardSession>,
    pub distrust: Vec<SavedCheatDistrust>,
}

impl Default for SavedCardGames {
    fn default() -> Self {
        Self {
            next_session_id: 1,
            rng: SimRng::from_seed(CARD_GAMES_SEED),
            last_auto_end_tick: 0,
            sessions: Vec::new(),
            distrust: Vec::new(),
        }
    }
}
