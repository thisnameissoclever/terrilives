use super::*;
use terri_core::{Agent, Needs, Path, Position, NEED_MAX};
use terri_sim::render_buffer::facing;

fn facing_of(handle: &SimHandle, person: u32) -> u32 {
    let buffer = handle.sim.render_buffer();
    let index = buffer
        .ids
        .iter()
        .position(|id| *id == person)
        .expect("walker");
    buffer.facings[index]
}

fn samples_of(handle: &SimHandle, person: u32) -> ((f32, f32), (f32, f32)) {
    let buffer = handle.sim.render_buffer();
    let index = buffer
        .ids
        .iter()
        .position(|id| *id == person)
        .expect("walker");
    (
        (
            buffer.prev_positions[index * 2],
            buffer.prev_positions[index * 2 + 1],
        ),
        (buffer.positions[index * 2], buffer.positions[index * 2 + 1]),
    )
}

#[test]
fn public_save_bytes_keep_a_corner_walkers_incoming_direction() {
    let mut source = SimHandle::new(16, 16);
    let agent = source
        .sim
        .world_mut()
        .spawn((
            Agent,
            Position { x: 2.0, y: 2.0 },
            Needs::all_at(NEED_MAX),
            Path {
                steps: vec![(3, 2), (3, 3)],
                cursor: 0,
            },
        ))
        .id();
    source.sim.sync_render_buffer();
    // 2 ticks at walk_ticks_per_tile = 2 arrives on the corner (3, 2) with (3, 3) next.
    for _ in 0..2 {
        source.tick();
    }
    let person = agent.index_u32();
    let (previous, current) = samples_of(&source, person);
    assert_ne!(previous, current);
    assert_eq!(facing_of(&source, person), facing::POSITIVE_Y);

    let bytes = source.save_bytes();
    assert_eq!(
        &bytes[SAVE_MAGIC.len()..SAVE_HEADER_BYTES],
        &SAVE_SCHEMA_VERSION.to_le_bytes()
    );
    let mut loaded = SimHandle::new(1, 1);
    assert!(loaded.load_bytes(&bytes));
    assert_eq!(samples_of(&loaded, person), (current, current));
    assert_eq!(facing_of(&loaded, person), facing::POSITIVE_X);
    assert_eq!(loaded.save_bytes(), bytes);
    assert_eq!(loaded.world_hash(), source.world_hash());

    // A V35 file has no walk steps, so the corner faces the next leg.
    let older = source.sim.save_snapshot_v35();
    let mut older_bytes = SAVE_MAGIC.to_vec();
    older_bytes.extend(35u16.to_le_bytes());
    older_bytes.extend(postcard::to_allocvec(&older).unwrap());
    assert!(loaded.load_bytes(&older_bytes));
    assert_eq!(loaded.world_hash(), source.world_hash());
    assert_eq!(facing_of(&loaded, person), facing::POSITIVE_Y);
    // Saving again before the next step records nothing, so the next load
    // still uses the next leg.
    let resaved = loaded.save_bytes();
    let (snapshot, tail) =
        postcard::take_from_bytes::<terri_core::SaveSnapshotV42>(&resaved[SAVE_HEADER_BYTES..])
            .unwrap();
    assert!(tail.is_empty());
    assert!(snapshot.walk_steps.is_empty());
    assert!(loaded.load_bytes(&resaved));
    assert_eq!(facing_of(&loaded, person), facing::POSITIVE_Y);
}

fn corner_walker_bytes() -> (SimHandle, u32, Vec<u8>) {
    let mut source = SimHandle::new(16, 16);
    let agent = source
        .sim
        .world_mut()
        .spawn((
            Agent,
            Position { x: 2.0, y: 2.0 },
            Needs::all_at(NEED_MAX),
            Path {
                steps: vec![(3, 2), (3, 3)],
                cursor: 0,
            },
        ))
        .id();
    source.sim.sync_render_buffer();
    // 2 ticks at walk_ticks_per_tile = 2 lands on (3, 2) before the corner turn.
    for _ in 0..2 {
        source.tick();
    }
    let bytes = source.save_bytes();
    (source, agent.index_u32(), bytes)
}

fn decode(bytes: &[u8]) -> terri_core::SaveSnapshotV42 {
    let (snapshot, tail) =
        postcard::take_from_bytes::<terri_core::SaveSnapshotV42>(&bytes[SAVE_HEADER_BYTES..])
            .unwrap();
    assert!(tail.is_empty());
    snapshot
}

fn encode(snapshot: &terri_core::SaveSnapshotV42) -> Vec<u8> {
    let mut bytes = SAVE_MAGIC.to_vec();
    bytes.extend(SAVE_SCHEMA_VERSION.to_le_bytes());
    bytes.extend(postcard::to_allocvec(snapshot).unwrap());
    bytes
}

#[test]
fn a_walk_step_row_that_does_not_fit_the_world_is_dropped_on_load() {
    let (source, person, bytes) = corner_walker_bytes();
    let saved = decode(&bytes);
    assert_eq!(saved.walk_steps.len(), 1);
    assert_eq!(saved.walk_steps[0].person, person);

    // A row on the walker's shown position, and a row naming somebody who
    // is not a living agent. Each is presentation only, so the save loads
    // and the walker simply has no stored step.
    let mut coincident = saved.clone();
    coincident.walk_steps[0].x = 3.0;
    coincident.walk_steps[0].y = 2.0;
    let mut missing = saved.clone();
    missing.walk_steps[0].person = 999_999;
    for snapshot in [coincident, missing] {
        let mut target = SimHandle::new(1, 1);
        assert!(target.load_bytes(&encode(&snapshot)));
        assert_eq!(target.world_hash(), source.world_hash());
        let resaved = decode(&target.save_bytes());
        let mut expected = saved.clone();
        expected.walk_steps.clear();
        assert_eq!(resaved, expected);
        assert_eq!(facing_of(&target, person), facing::POSITIVE_Y);
    }

    // A bad row beside a good one drops only the bad row.
    let mut extra = saved.clone();
    extra.walk_steps.push(terri_core::SavedWalkStep {
        person: 999_999,
        x: 0.0,
        y: 0.0,
    });
    let mut target = SimHandle::new(1, 1);
    assert!(target.load_bytes(&encode(&extra)));
    assert_eq!(decode(&target.save_bytes()).walk_steps, saved.walk_steps);
    assert_eq!(facing_of(&target, person), facing::POSITIVE_X);
}

#[test]
fn malformed_walk_step_rows_refuse_the_save_and_leave_the_game_unchanged() {
    let (_, _, bytes) = corner_walker_bytes();
    let saved = decode(&bytes);
    let step = saved.walk_steps[0];

    let mut repeated = saved.clone();
    repeated.walk_steps.push(step);
    let mut not_finite = saved.clone();
    not_finite.walk_steps[0].x = f32::NAN;
    let mut infinite = saved.clone();
    infinite.walk_steps[0].y = f32::INFINITY;

    let mut target = SimHandle::new(16, 16);
    let before = target.save_bytes();
    let hash = target.world_hash();
    for snapshot in [repeated, not_finite, infinite] {
        assert!(!target.load_bytes(&encode(&snapshot)));
        assert_eq!(target.world_hash(), hash);
        assert_eq!(target.save_bytes(), before);
    }
    assert!(target.load_bytes(&bytes));
}
