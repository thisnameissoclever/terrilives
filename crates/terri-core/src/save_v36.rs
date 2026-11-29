//! Schema 36: illness slice 1 (issue 380, [IL-save] in
//! `docs/specs/2026-11-28-illness.md`).

use crate::{SaveSnapshotV35, SimId};
use serde::{Deserialize, Serialize};

/// One housemate's illness: its kind, the game minute it began and its
/// length in whole game days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedIllness {
    pub sim: SimId,
    pub kind: u16,
    pub start_tick: u64,
    pub length_days: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV36 {
    pub previous: SaveSnapshotV35,
    /// True when the household has switched common illnesses off.
    pub common_illness_off: bool,
    /// Current illnesses, in ascending `sim` order.
    pub illnesses: Vec<SavedIllness>,
    /// Each waiting common illness setting command, beside its position in
    /// the whole queue, in ascending position order. Every older writer
    /// leaves these out of its records and out of its position counts.
    pub queued_common_illness: Vec<(u32, bool)>,
}

impl std::ops::Deref for SaveSnapshotV36 {
    type Target = SaveSnapshotV35;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV36 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
