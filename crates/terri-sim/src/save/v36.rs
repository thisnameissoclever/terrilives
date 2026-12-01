use std::collections::BTreeMap;

use bevy_ecs::prelude::World;
use terri_core::{save_v36::SavedWalkStep, Agent, Entity, Position, SaveSnapshotV36};

use super::{v35, Carried, SaveError, MAX_ENTITIES};
use crate::{portals, walk_steps::WalkSteps, Sim};

fn rows(sim: &Sim) -> Vec<SavedWalkStep> {
    sim.world().resource::<WalkSteps>().rows.clone()
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV36 {
    SaveSnapshotV36 {
        previous: v35::capture(sim),
        walk_steps: rows(sim),
    }
}

pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV36 {
    SaveSnapshotV36 {
        previous: v35::capture_without_commands(sim),
        walk_steps: rows(sim),
    }
}

fn validate_shape(rows: &[SavedWalkStep]) -> Result<(), SaveError> {
    if rows.len() > MAX_ENTITIES
        || rows.windows(2).any(|pair| pair[0].person >= pair[1].person)
        || rows
            .iter()
            .any(|step| !step.x.is_finite() || !step.y.is_finite())
    {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

/// The rows that still fit the restored world.
///
/// A walk step is presentation only, so a row that names somebody who is not
/// a living agent, or that sits exactly on the walker's shown position, is
/// dropped instead of refusing the save. That walker then has no stored step
/// and faces the next path leg, as after a load of an older save. Malformed
/// rows are refused earlier by [`validate_shape`].
fn live_rows(world: &World, rows: Vec<SavedWalkStep>) -> Vec<SavedWalkStep> {
    if rows.is_empty() {
        return rows;
    }
    let Some(mut query) = world.try_query::<(Entity, &Agent, &Position)>() else {
        return Vec::new();
    };
    let agents: BTreeMap<u32, (Entity, Position)> = query
        .iter(world)
        .map(|(entity, _, position)| (entity.index_u32(), (entity, *position)))
        .collect();
    rows.into_iter()
        .filter(|step| {
            agents.get(&step.person).is_some_and(|(entity, position)| {
                let shown = portals::crossing_position(world, *entity, *position);
                step.x != shown.x || step.y != shown.y
            })
        })
        .collect()
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV36,
    content: &'static terri_data::ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV36 {
        previous,
        walk_steps,
    } = snapshot;
    validate_shape(&walk_steps)?;
    let mut candidate = v35::restore(previous, content, carried)?;
    let rows = live_rows(&candidate.world, walk_steps);
    candidate.world.insert_resource(WalkSteps { rows });
    // The load that adopts this sim syncs again. Syncing here leaves a
    // candidate that is already facing along the saved step.
    candidate.sync_render_buffer_after_commands();
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;
    use terri_core::{Agent, Path, Position};

    fn corner_snapshot() -> (Sim, SaveSnapshotV36) {
        let mut sim = Sim::new_with_lot(16, 16);
        sim.world_mut().spawn((
            Agent,
            Position { x: 2.0, y: 2.0 },
            Path {
                steps: vec![(3, 2), (3, 3)],
                cursor: 0,
            },
        ));
        sim.sync_render_buffer();
        for _ in 0..4 {
            sim.tick();
            sim.sync_render_buffer();
        }
        let snapshot = sim.save_snapshot_v36();
        assert!(!snapshot.walk_steps.is_empty());
        (sim, snapshot)
    }

    fn rejects(snapshot: SaveSnapshotV36) {
        let (live, _) = corner_snapshot();
        let hash = live.world_hash();
        let before = live.save_snapshot_v36();
        let mut target = live;
        assert!(target.load_snapshot_v36(snapshot).is_err());
        assert_eq!(target.world_hash(), hash);
        assert_eq!(target.save_snapshot_v36(), before);
    }

    #[test]
    fn malformed_walk_steps_leave_the_running_game_unchanged() {
        let (_, snapshot) = corner_snapshot();
        let step = snapshot.walk_steps[0];

        let mut duplicate = snapshot.clone();
        duplicate.walk_steps.push(step);
        rejects(duplicate);

        let mut descending = snapshot.clone();
        descending.walk_steps.insert(
            0,
            SavedWalkStep {
                person: step.person.saturating_add(1),
                x: 0.0,
                y: 0.0,
            },
        );
        rejects(descending);

        let mut not_finite = snapshot.clone();
        not_finite.walk_steps[0].x = f32::NAN;
        rejects(not_finite);

        let mut infinite = snapshot.clone();
        infinite.walk_steps[0].y = f32::INFINITY;
        rejects(infinite);
    }

    #[test]
    fn more_walk_steps_than_the_entity_cap_are_refused() {
        let (_, mut snapshot) = corner_snapshot();
        snapshot.walk_steps = (0..=MAX_ENTITIES as u32)
            .map(|person| SavedWalkStep {
                person,
                x: 0.0,
                y: 0.0,
            })
            .collect();
        rejects(snapshot);
    }

    #[test]
    fn stored_walk_steps_do_not_change_what_the_simulation_does_next() {
        let (_, snapshot) = corner_snapshot();
        let mut bare = snapshot.clone();
        bare.walk_steps.clear();
        let mut with_steps = Sim::new_with_lot(1, 1);
        with_steps
            .load_snapshot_v36(snapshot)
            .expect("a save with walk steps loads");
        let mut without_steps = Sim::new_with_lot(1, 1);
        without_steps
            .load_snapshot_v36(bare)
            .expect("a save without walk steps loads");
        for _ in 0..12 {
            with_steps.tick();
            with_steps.sync_render_buffer();
            without_steps.tick();
            without_steps.sync_render_buffer();
            assert_eq!(with_steps.world_hash(), without_steps.world_hash());
        }
    }

    /// Loads `snapshot` into a fresh game and returns the stored rows.
    fn loaded_rows(snapshot: &SaveSnapshotV36, hash: u64) -> Vec<SavedWalkStep> {
        let mut target = Sim::new_with_lot(1, 1);
        target
            .load_snapshot_v36(snapshot.clone())
            .expect("a walk step that does not fit is dropped, not refused");
        assert_eq!(target.world_hash(), hash);
        let loaded = target.save_snapshot_v36();
        assert_eq!(loaded.previous, snapshot.previous);
        loaded.walk_steps
    }

    #[test]
    fn walk_steps_that_do_not_fit_the_world_are_dropped_on_load() {
        let (live, snapshot) = corner_snapshot();
        let hash = live.world_hash();
        assert_eq!(loaded_rows(&snapshot, hash), snapshot.walk_steps);

        let mut missing = snapshot.clone();
        missing.walk_steps[0].person = 999_999;
        assert!(loaded_rows(&missing, hash).is_empty());

        let mut coincident = snapshot.clone();
        coincident.walk_steps[0].x = 3.0;
        coincident.walk_steps[0].y = 2.0;
        assert!(loaded_rows(&coincident, hash).is_empty());

        // Only the row that does not fit goes.
        let mut extra = snapshot.clone();
        extra.walk_steps.push(SavedWalkStep {
            person: 999_999,
            x: 0.0,
            y: 0.0,
        });
        assert_eq!(loaded_rows(&extra, hash), snapshot.walk_steps);
    }
}
