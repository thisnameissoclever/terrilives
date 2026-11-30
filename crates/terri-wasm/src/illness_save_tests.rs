//! Schema 35 saves from before illness (issue 380, [IL-save] in
//! `docs/specs/2026-11-28-illness.md`), read from bytes the schema 37
//! writer did not produce. The fixtures and their producer are described in
//! `tests/fixtures/illness-v35/README.md`.
use super::*;
use terri_core::{SavedIllness, SimCommand, SimId};

const FIXTURES: [(&str, &[u8]); 2] = [
    (
        "new-game-two-days-evening",
        include_bytes!("../tests/fixtures/illness-v35/new-game-two-days-evening.sav"),
    ),
    (
        "worker-mid-week",
        include_bytes!("../tests/fixtures/illness-v35/worker-mid-week.sav"),
    ),
];

fn version(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[SAVE_MAGIC.len()], bytes[SAVE_MAGIC.len() + 1]])
}

/// Every living housemate's entity index, in the order the save lists them.
fn housemate_indices(handle: &SimHandle) -> Vec<u32> {
    handle
        .sim
        .save_snapshot_v6()
        .legacy
        .world
        .entities
        .iter()
        .filter(|entity| entity.agent)
        .map(|entity| entity.index)
        .collect()
}

fn housemates_are_ill(handle: &SimHandle) -> bool {
    housemate_indices(handle)
        .into_iter()
        .any(|index| handle.sim.illness_of(index).is_some())
}

/// A shipped household whose first housemate has a seven-day flu, so a
/// load that kept illness state would show it.
fn ill_handle() -> SimHandle {
    let mut handle = SimHandle::from_lot();
    let first = SimId(handle.sim_id_of(housemate_indices(&handle)[0]));
    let mut snapshot = handle.sim.save_snapshot_v37();
    snapshot.illnesses = vec![SavedIllness {
        sim: first,
        kind: 2,
        start_tick: 0,
        length_days: 7,
    }];
    handle
        .sim
        .load_snapshot_v37(snapshot)
        .expect("an ill household loads");
    assert!(housemates_are_ill(&handle));
    handle
}

/// A shipped household with common illnesses switched off.
fn handle_with_the_setting_off() -> SimHandle {
    let mut handle = SimHandle::from_lot();
    assert!(handle.enqueue_command(
        &postcard::to_allocvec(&SimCommand::SetCommonIllness { enabled: false }).unwrap()
    ));
    handle.sim.flush_commands();
    assert!(!handle.sim.common_illness_enabled());
    handle
}

/// [IL-tests] item 12: each schema 35 fixture loads with common illnesses
/// on and nobody ill, even into a world that had either, then saves as
/// schema 37 and continues for two game days exactly like a fresh load of
/// the same fixture.
#[test]
fn schema_35_saves_load_with_common_illness_on_and_no_illness() {
    for (name, bytes) in FIXTURES {
        assert_eq!(version(bytes), 35, "{name}");
        let mut off = handle_with_the_setting_off();
        assert!(off.load_bytes(bytes), "{name} loads");
        assert!(
            off.sim.common_illness_enabled(),
            "{name} turns the setting on"
        );
        let mut handle = ill_handle();
        assert!(handle.load_bytes(bytes), "{name} loads");
        assert!(!housemates_are_ill(&handle), "{name} leaves nobody ill");
        let current = handle.save_bytes();
        assert_eq!(
            version(&current),
            terri_core::SAVE_SCHEMA_VERSION,
            "{name} saves as the current schema"
        );
        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&current), "{name} reloads");
        let mut fresh = SimHandle::from_lot();
        assert!(fresh.load_bytes(bytes));
        assert_eq!(resumed.sim.world_hash(), fresh.sim.world_hash(), "{name}");
        for tick in 0..2 * 1440 {
            resumed.tick();
            fresh.tick();
            assert_eq!(
                resumed.sim.world_hash(),
                fresh.sim.world_hash(),
                "{name} tick {tick}"
            );
        }
    }
}
