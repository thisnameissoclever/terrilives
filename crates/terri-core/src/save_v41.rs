//! Schema 41: optional career shift minigame state and queued commands (issue #397).

use crate::career_minigames::{SavedCareerMinigameCommand, SavedCareerMinigames};
use crate::SaveSnapshotV40;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV41 {
    pub previous: SaveSnapshotV40,
    /// Persistent career minigame state (`None` only in pre-V41 saves).
    pub career_minigames: Option<SavedCareerMinigames>,
    /// Queued career minigame commands alongside their whole-queue positions.
    pub queued_career_minigame_commands: Vec<(u32, SavedCareerMinigameCommand)>,
}

impl std::ops::Deref for SaveSnapshotV41 {
    type Target = SaveSnapshotV40;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV41 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
