//! Schema 40: persistent neighborhood cast and social gatherings (issue #396).

use crate::neighborhood::{SavedGatheringCommand, SavedGatherings, SavedNeighborhood};
use crate::SaveSnapshotV39;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV40 {
    pub previous: SaveSnapshotV39,
    /// Saved entity indices of currently promoted on-lot visitors, ascending.
    pub visitors: Vec<u32>,
    /// Persistent neighborhood registry (`None` only in pre-V40 saves).
    pub neighborhood: Option<SavedNeighborhood>,
    /// Active gathering, on-lot visitor timers, and history (`None` in pre-V40 saves).
    pub gatherings: Option<SavedGatherings>,
    /// Sorted pairs `(sim_id, met_sim_ids)` for household members, ascending by `sim_id`.
    pub met_sims: Vec<(u32, Vec<u32>)>,
    /// Queued gathering commands alongside their whole-queue positions.
    pub queued_gathering_commands: Vec<(u32, SavedGatheringCommand)>,
}

impl std::ops::Deref for SaveSnapshotV40 {
    type Target = SaveSnapshotV39;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV40 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
