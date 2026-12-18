//! Schema 42: gathering dinner runtime state and autonomous cooldowns.

use crate::neighborhood::SavedGatheringRuntime;
use crate::SaveSnapshotV41;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV42 {
    pub previous: SaveSnapshotV41,
    /// Persistent gathering dinner runtime state (`None` in pre-V42 saves).
    pub gathering_runtime: Option<SavedGatheringRuntime>,
}

impl std::ops::Deref for SaveSnapshotV42 {
    type Target = SaveSnapshotV41;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV42 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
