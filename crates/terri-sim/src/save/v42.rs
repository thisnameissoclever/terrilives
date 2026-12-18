//! Schema 42: gathering dinner seating/eating runtime state and autonomous cooldowns.

use super::{v41, Carried, SaveError};
use crate::Sim;
use bevy_ecs::prelude::World;
use terri_core::SaveSnapshotV42;
use terri_data::ContentPack;

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV42 {
    SaveSnapshotV42 {
        previous: v41::capture(sim),
        gathering_runtime: crate::gatherings::snapshot_runtime(sim.world()),
    }
}

/// Captures a transaction baseline without modifying the live input queue.
pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV42 {
    SaveSnapshotV42 {
        previous: v41::capture_without_commands(sim),
        gathering_runtime: crate::gatherings::snapshot_runtime(sim.world()),
    }
}

pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    crate::gatherings::validate_runtime_live(world)
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV42,
    content: &'static ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV42 {
        previous,
        gathering_runtime,
    } = snapshot;
    let mut candidate = v41::restore(previous, content, carried)?;
    crate::gatherings::restore_runtime(candidate.world_mut(), gathering_runtime)?;
    candidate.sync_render_buffer_after_commands();
    Ok(candidate)
}
