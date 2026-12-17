//! Schema 39: personal honesty and household card games (issue #394).

use crate::card_games::{SavedCardCommand, SavedCardGames};
use crate::SaveSnapshotV38;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV39 {
    pub previous: SaveSnapshotV38,
    /// Stable SimId and nondefault honesty (1..=100), ascending by SimId.
    pub honesty: Vec<(u32, u8)>,
    /// Active card-game sessions, RNG stream, and resolved cheat distrust records.
    pub card_games: Option<SavedCardGames>,
    /// Queued card-game commands alongside their whole-queue positions.
    pub queued_card_commands: Vec<(u32, SavedCardCommand)>,
}

impl std::ops::Deref for SaveSnapshotV39 {
    type Target = SaveSnapshotV38;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV39 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
