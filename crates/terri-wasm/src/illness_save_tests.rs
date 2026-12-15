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
    let mut snapshot = handle.sim.save_snapshot_v38();
    snapshot.illnesses = vec![SavedIllness {
        sim: first,
        kind: 2,
        start_tick: 0,
        length_days: 7,
    }];
    handle
        .sim
        .load_snapshot_v38(snapshot)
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

/// Illness slice 2, Task 8: a schema 37 save of a worker ill before a shift
/// (`tests/fixtures/illness-v37/README.md`) loads with no sick-day lists,
/// saves as the current schema with both lists empty, and the worker's next
/// shift is decided at its start from the saved illness.
#[test]
fn schema_37_save_of_an_ill_worker_loads_and_decides_at_the_next_start() {
    const WORKER: u32 = 34;
    const SAVED_AT: u64 = 10_410;
    const START: u64 = 10_440;
    const END: u64 = 10_920;
    let bytes: &[u8] = include_bytes!("../tests/fixtures/illness-v37/worker-ill-before-shift.sav");
    assert_eq!(version(bytes), 37);
    let mut handle = SimHandle::from_lot();
    assert!(handle.load_bytes(bytes), "the schema 37 save loads");
    let now = |handle: &SimHandle| handle.sim.world().resource::<terri_core::SimClock>().tick;
    assert_eq!(now(&handle), SAVED_AT);
    assert!(handle.sim.illness_of(WORKER).is_some(), "the flu loads");
    assert_eq!(handle.sim.sick_day_of(WORKER), None);
    let current = handle.save_bytes();
    assert_eq!(version(&current), terri_core::SAVE_SCHEMA_VERSION);
    let snapshot = handle.sim.save_snapshot_v38();
    assert!(snapshot.kept_home.is_empty() && snapshot.sick_days.is_empty());
    while now(&handle) < START {
        handle.tick();
    }
    assert_eq!(
        handle.sim.sick_day_of(WORKER),
        Some(terri_sim::attendance::SickDayView::Home {
            start_tick: START,
            end_tick: END,
            kind: 2,
        }),
        "the worker is kept home at the next start"
    );
}

/// Illness slice 2, Task 8 Step 4 ([L-save-tail-offset-fixtures]): schema 38
/// appends the kept-home and sick-day lists to the schema 37 payload. With
/// one row in each, every cut that ends inside them, including a cut at the
/// schema 37 boundary, and a trailing byte are refused without touching the
/// live world, and the whole save loads and saves the same bytes.
#[test]
fn every_cut_inside_the_sick_day_lists_is_refused() {
    const WORKER: u32 = 34;
    const NEXT_START: u64 = 10_440 + 1_440;
    let bytes: &[u8] = include_bytes!("../tests/fixtures/illness-v37/worker-ill-before-shift.sav");
    let mut source = SimHandle::from_lot();
    assert!(source.load_bytes(bytes));
    let now = |handle: &SimHandle| handle.sim.world().resource::<terri_core::SimClock>().tick;
    while now(&source) <= NEXT_START {
        source.tick();
    }
    assert!(
        matches!(
            source.sim.sick_day_of(WORKER),
            Some(terri_sim::attendance::SickDayView::Home { .. })
        ),
        "kept home again on the next working day"
    );
    let v38_snapshot = source.sim.save_snapshot_v38();
    assert_eq!(v38_snapshot.kept_home.len(), 1, "one kept-home row");
    assert_eq!(v38_snapshot.sick_days.len(), 1, "one settled sick day");
    let mut v38_bytes = SAVE_MAGIC.to_vec();
    v38_bytes.extend(38u16.to_le_bytes());
    v38_bytes.extend(postcard::to_allocvec(&v38_snapshot).unwrap());
    let mut tail = postcard::to_allocvec(&v38_snapshot.kept_home).unwrap();
    tail.extend(postcard::to_allocvec(&v38_snapshot.sick_days).unwrap());
    assert!(v38_bytes.ends_with(&tail), "the lists are the last fields");
    let boundary = v38_bytes.len() - tail.len();

    let mut live = SimHandle::from_lot();
    let before = live.save_bytes();
    let hash = live.sim.world_hash();
    for cut in boundary..v38_bytes.len() {
        assert!(!live.load_bytes(&v38_bytes[..cut]), "accepted cut {cut}");
        assert_eq!(live.save_bytes(), before, "cut {cut} changed the world");
        assert_eq!(live.sim.world_hash(), hash, "cut {cut} changed the hash");
    }
    let mut trailing = v38_bytes.clone();
    trailing.push(0);
    assert!(!live.load_bytes(&trailing), "accepted a trailing byte");
    assert_eq!(live.save_bytes(), before);
    assert!(
        live.load_bytes(&v38_bytes),
        "the whole schema 38 save loads"
    );
    let current = live.save_bytes();
    assert_eq!(version(&current), terri_core::SAVE_SCHEMA_VERSION);
    let mut reloaded = SimHandle::from_lot();
    assert!(reloaded.load_bytes(&current));
    assert_eq!(reloaded.save_bytes(), current);
}
