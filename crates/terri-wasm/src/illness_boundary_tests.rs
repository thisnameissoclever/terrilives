//! Illness across the wasm boundary (issue 380, [IL-calls] in
//! `docs/specs/2026-11-28-illness.md`): what a housemate's illness reads as,
//! its label, and the household setting, which is only staged here and
//! applied by the drain. `web/tests/illness-wasm.test.ts` repeats the kind,
//! day and stage cases through the release wasm.
use super::*;
use terri_core::admin::{AdminChange, AdminEdit};
use terri_core::SimClock;

/// Replaces the handle's content with the same pack without illness kinds,
/// so a test that guards an unrelated mechanism cannot change with the
/// illness tuning ([IL-save] item 12). This crate cannot name
/// `terri_data::shipped_without_illness`, so it builds the same pack here.
/// A load keeps the handle's content, so call it before loading.
pub(crate) fn without_illness(handle: &mut SimHandle) {
    let mut pack = handle.sim.world().resource::<Content>().0.clone();
    pack.illness.kinds.clear();
    handle
        .sim
        .world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
}

/// The shipped tuning's flu code.
const FLU: u32 = 2;

/// Entity indices of the living housemates, then of one piece of furniture.
fn housemates_and_furniture(handle: &SimHandle) -> (Vec<u32>, u32) {
    let entities = handle.sim.save_snapshot_v6().legacy.world.entities;
    let people = entities
        .iter()
        .filter(|e| e.agent)
        .map(|e| e.index)
        .collect();
    let furniture = entities
        .iter()
        .find(|e| !e.agent)
        .expect("the shipped lot has furniture")
        .index;
    (people, furniture)
}

fn day_ticks(handle: &SimHandle) -> u32 {
    handle.sim.world().resource::<Content>().0.tuning.day_ticks
}

/// The shipped household a week in, with the clock moved rather than run so
/// nothing else changes, and its first housemate given a seven-day flu
/// `elapsed` minutes into its course.
fn flu_at(elapsed: u32) -> (SimHandle, u32) {
    let mut handle = SimHandle::from_lot();
    let week = 7 * u64::from(day_ticks(&handle));
    handle.sim.world_mut().resource_mut::<SimClock>().tick = week;
    let (people, _) = housemates_and_furniture(&handle);
    let index = people[0];
    assert_eq!(handle.admin_begin(), 0);
    let start = AdminEdit::StartIllness {
        sim: handle.sim_id_of(index),
        kind: FLU,
        length_days: 7,
        elapsed_minutes: elapsed,
    };
    let bytes = postcard::to_allocvec(&SimCommand::Admin(Box::new(AdminChange {
        edits: vec![start],
    })))
    .unwrap();
    assert_eq!(handle.admin_apply(&bytes), vec![1, 0, 0, 1]);
    handle.admin_end();
    (handle, index)
}

#[test]
fn illness_of_is_empty_for_a_well_housemate_and_for_furniture() {
    let handle = SimHandle::from_lot();
    let (people, furniture) = housemates_and_furniture(&handle);
    for index in people {
        assert!(handle.illness_of(index).is_empty(), "housemate {index}");
    }
    assert!(handle.illness_of(furniture).is_empty());
    assert!(handle.illness_of(u32::MAX).is_empty());
}

/// `[kind code, whole days since onset, stage code]`. The first and last
/// minutes hold for any valid stage shares.
#[test]
fn illness_of_reports_kind_days_and_stage() {
    let day = day_ticks(&SimHandle::from_lot());
    let (handle, index) = flu_at(0);
    assert_eq!(handle.illness_of(index), vec![2.0, 0.0, 0.0]);
    let (handle, index) = flu_at(3 * day);
    assert_eq!(handle.illness_of(index)[..2], [2.0, 3.0]);
    let (handle, index) = flu_at(7 * day - 1);
    assert_eq!(handle.illness_of(index), vec![2.0, 6.0, 2.0]);
}

#[test]
fn illness_label_of_is_empty_when_well() {
    let handle = SimHandle::from_lot();
    let (people, furniture) = housemates_and_furniture(&handle);
    assert_eq!(handle.illness_label_of(people[0]), "");
    assert_eq!(handle.illness_label_of(furniture), "");
    let (ill, index) = flu_at(0);
    assert_eq!(ill.illness_label_of(index), "Flu");
}

/// The label of a kind by its code, for the sick-day lines that name an
/// illness after it has ended: the shipped cold and flu, and empty for a
/// code no kind has, including one too large for a kind code.
#[test]
fn illness_kind_label_reads_the_content_label_by_code() {
    let handle = SimHandle::from_lot();
    assert_eq!(handle.illness_kind_label(1), "Cold");
    assert_eq!(handle.illness_kind_label(FLU), "Flu");
    assert_eq!(handle.illness_kind_label(0), "");
    assert_eq!(handle.illness_kind_label(99), "");
    assert_eq!(handle.illness_kind_label(u32::from(u16::MAX) + 1 + FLU), "");
}

/// True means the command was queued; nothing changes until the drain.
#[test]
fn set_common_illness_enabled_is_queue_acceptance_only() {
    let mut handle = SimHandle::from_lot();
    assert!(handle.common_illness_enabled());
    assert!(handle.set_common_illness_enabled(false));
    assert!(
        handle.common_illness_enabled(),
        "not applied before the drain"
    );
    handle.flush_commands();
    assert!(!handle.common_illness_enabled());
    assert!(handle.set_common_illness_enabled(true));
    handle.flush_commands();
    assert!(handle.common_illness_enabled());
}

/// The cross-target golden for illness ([L13]): the shipped household with
/// a seven-day flu started on its second housemate through the admin panel
/// at tick 0, then 28 game days, in which the origin roll also starts at
/// least one illness. `web/tests/illness-wasm.test.ts` runs the same
/// scenario through the release wasm and holds the same constant.
///
/// Why the second housemate: the roll draws from the world digest, so any
/// change to behaviour reshuffles it. After illness slice 2 the flu on the
/// first housemate rolled nothing until day 73. A deterministic search over
/// the housemate, the flu's length and a lead of whole days before the start
/// found that the same seven-day flu on the second housemate rolls a cold for
/// the third six days and 23 hours in, early enough for the window to hold
/// the rolled cold's whole course.
/// When a later change loses the onset again, repeat that search: replay each
/// variant from a fresh shipped household, stop at the first onset or day 28,
/// and prefer the variant closest to this one with an onset by about day 21.
// Updated for PR #382 + PR #392 + #394 autonomous card game (fires once around Day 26; chair comfort and personality scaling); onsets >= 1 still holds.
const ILLNESS_REPLAY_GOLDEN: u64 = 6_577_587_813_647_234_720;

#[test]
fn shipped_household_illness_replay_matches_its_golden_vector() {
    let mut handle = SimHandle::from_lot();
    let (people, _) = housemates_and_furniture(&handle);
    assert_eq!(handle.admin_begin(), 0);
    let start = AdminEdit::StartIllness {
        sim: handle.sim_id_of(people[1]),
        kind: FLU,
        length_days: 7,
        elapsed_minutes: 0,
    };
    let bytes = postcard::to_allocvec(&SimCommand::Admin(Box::new(AdminChange {
        edits: vec![start],
    })))
    .unwrap();
    assert_eq!(handle.admin_apply(&bytes), vec![1, 0, 0, 1]);
    handle.admin_end();
    for _ in 0..28 * day_ticks(&handle) {
        handle.tick();
    }
    let onsets = handle.sim.illness_diagnostics().onsets;
    assert!(onsets >= 1, "the replay also rolls an illness");
    assert_eq!(handle.world_hash(), ILLNESS_REPLAY_GOLDEN);
}

/// Give the flu (illness slice 2): the shipped flu with a length inside its
/// course for a housemate, the same twice in one minute, and empty for
/// furniture and for no one.
#[test]
fn flu_start_of_reads_the_flu_and_a_length_for_a_housemate() {
    let handle = SimHandle::from_lot();
    let (people, furniture) = housemates_and_furniture(&handle);
    let read = handle.flu_start_of(people[0]);
    assert_eq!(read.len(), 2, "{read:?}");
    assert_eq!(read[0], FLU);
    assert!((7..=14).contains(&read[1]), "{read:?}");
    assert_eq!(handle.flu_start_of(people[0]), read);
    assert!(handle.flu_start_of(furniture).is_empty());
    assert!(handle.flu_start_of(u32::MAX).is_empty());
}
