//! Schema 38: sick days (illness slice 2, [IL-save] in
//! `docs/specs/2026-11-28-illness.md` and the save changes of
//! `docs/superpowers/plans/2026-11-30-illness-slice-2.md`).

use crate::{SaveSnapshotV37, SimId};
use serde::{Deserialize, Serialize};

/// The open shift a worker was kept home sick for, by its start. The
/// decision is made once, when the shift starts, so it is saved rather than
/// worked out again from the illness on load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedKeptHome {
    pub sim: SimId,
    pub start_tick: u64,
    /// The code of the illness kind that kept them home, kept after the
    /// illness ends so the shift can still be named for it.
    pub kind: u16,
}

/// A settled shift that was a sick day, by its start, with the score that
/// joined its week.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedSickDay {
    pub sim: SimId,
    pub start_tick: u64,
    pub score: f32,
    /// The code of the illness kind that kept them home.
    pub kind: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV38 {
    pub previous: SaveSnapshotV37,
    /// Each worker kept home for their open shift, in ascending `sim` order,
    /// at most one per person.
    pub kept_home: Vec<SavedKeptHome>,
    /// Each settled sick day, in ascending `(sim, start_tick)` order.
    pub sick_days: Vec<SavedSickDay>,
}

impl std::ops::Deref for SaveSnapshotV38 {
    type Target = SaveSnapshotV37;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV38 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
