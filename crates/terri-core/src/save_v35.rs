//! Durable, directional company mood proximity.

use crate::{SaveSnapshotV33, SimId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCompanyMood {
    pub subject: SimId,
    pub companion: SimId,
    pub units: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSnapshotV35 {
    pub previous: SaveSnapshotV33,
    /// Nonzero effective proximity, ordered by subject and then companion.
    pub company_mood: Vec<SavedCompanyMood>,
}

impl std::ops::Deref for SaveSnapshotV35 {
    type Target = SaveSnapshotV33;

    fn deref(&self) -> &Self::Target {
        &self.previous
    }
}

impl std::ops::DerefMut for SaveSnapshotV35 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.previous
    }
}
