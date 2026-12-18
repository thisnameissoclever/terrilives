//! Illness slice 2 across the wasm boundary
//! (`docs/superpowers/plans/2026-11-30-illness-slice-2.md`): an ill
//! housemate's walking pace and the sick-day reads.
//! `web/tests/sick-day-wasm.test.ts` repeats
//! `ill_walking_minutes_per_tile_match_in_the_browser_build` and the sick-day
//! reads through the release wasm, with the same constants ([L13],
//! [IL-tests] item 9).
use super::*;
use terri_core::admin::{AdminChange, AdminEdit};

/// The shipped tuning's cold and flu codes.
const COLD: u32 = 1;
const FLU: u32 = 2;

/// The render row of the first housemate, the first row with a `SimId`,
/// and that `SimId`. The browser test finds the same row the same way.
fn first_housemate(handle: &SimHandle) -> (usize, u32) {
    let buffer = handle.sim.render_buffer();
    let row = buffer
        .sim_ids
        .iter()
        .position(|id| *id != u32::MAX)
        .expect("the shipped lot has a housemate");
    (row, buffer.sim_ids[row])
}

/// The shipped household two days in, its first housemate given `illness`
/// (a kind, a length in days and the minutes already elapsed) through the
/// admin edit, then a further 1,200 minutes of ordinary life. Returns the
/// minutes in which the housemate moved and the tiles they arrived on. Every
/// arrival snaps onto a whole tile, so a minute whose position is whole in
/// both coordinates ends a tile.
fn walking(illness: Option<(u32, u32, u32)>) -> (u32, u32) {
    let mut handle = SimHandle::from_lot();
    let day = handle.sim.world().resource::<Content>().0.tuning.day_ticks;
    for _ in 0..2 * day {
        handle.tick();
    }
    let (row, sim) = first_housemate(&handle);
    if let Some((kind, length_days, elapsed_minutes)) = illness {
        assert_eq!(handle.admin_begin(), 0);
        let start = AdminEdit::StartIllness {
            sim,
            kind,
            length_days,
            elapsed_minutes,
        };
        let bytes = postcard::to_allocvec(&SimCommand::Admin(Box::new(AdminChange {
            edits: vec![start],
        })))
        .unwrap();
        assert_eq!(handle.admin_apply(&bytes), vec![1, 0, 0, 1]);
        handle.admin_end();
    }
    let position = |handle: &SimHandle| {
        let buffer = handle.sim.render_buffer();
        assert_eq!(
            buffer.sim_ids[row], sim,
            "the row still holds the housemate"
        );
        (buffer.positions[row * 2], buffer.positions[row * 2 + 1])
    };
    let mut previous = position(&handle);
    let (mut moving, mut tiles) = (0u32, 0u32);
    for _ in 0..1_200 {
        handle.tick();
        let now = position(&handle);
        if now != previous {
            moving += 1;
            if now.0.fract() == 0.0 && now.1.fract() == 0.0 {
                tiles += 1;
            }
        }
        previous = now;
    }
    (moving, tiles)
}

/// [IL-tests] item 9: the minutes per tile an ill housemate walks are the
/// same natively and in the browser build. A cold 1,296 minutes into a
/// three-day course and a flu 2,520 minutes into a seven-day course are at
/// their worst for the whole measurement. Ordinary life includes diagonal
/// steps and stops, so these are not the straight-line paces `terri-sim`'s
/// `illness::walk_tests` measures; what matters is that the browser build
/// reproduces them exactly.
///
/// The counts depend on the shipped illness tuning, so they were pinned in
/// plan Task 11, after Task 10 settled it (plan global constraint 11), each
/// as minutes moving and tiles arrived on. `web/tests/sick-day-wasm.test.ts`
/// holds the same constants.
// Updated for PR #382 (e0b5ef69c), PR #392 (3d11ca2ad), and 2x walk pace (#394/#396/#397);
// verified CardGames == None and monotonic min/tile (1.972 < 3.331 < 3.806).
const WALKING_WELL: (u32, u32) = (211, 107);
const WALKING_COLD: (u32, u32) = (483, 145);
const WALKING_FLU: (u32, u32) = (548, 144);

#[test]
fn ill_walking_minutes_per_tile_match_in_the_browser_build() {
    let well = walking(None);
    let cold = walking(Some((COLD, 3, 1_296)));
    let flu = walking(Some((FLU, 7, 2_520)));
    assert_eq!((well, cold, flu), (WALKING_WELL, WALKING_COLD, WALKING_FLU));
    let per_tile = |(moving, tiles): (u32, u32)| f64::from(moving) / f64::from(tiles);
    assert!(per_tile(cold) > per_tile(well) && per_tile(flu) > per_tile(cold));
}

/// The schema 37 save of the shipped worker with a flu at its peak, 30
/// minutes before a shift from tick 10,440 to 10,920
/// (`tests/fixtures/illness-v37/README.md`). The browser test loads the same
/// bytes.
const ILL_WORKER: &[u8] =
    include_bytes!("../tests/fixtures/illness-v37/worker-ill-before-shift.sav");
const WORKER: u32 = 34;
const START: u64 = 10_440;
const END: u64 = 10_920;

fn now(handle: &SimHandle) -> u64 {
    handle.sim.world().resource::<terri_core::SimClock>().tick
}

fn run_to(handle: &mut SimHandle, tick: u64) {
    while now(handle) < tick {
        handle.tick();
    }
}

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

fn ill_worker() -> SimHandle {
    let mut handle = SimHandle::from_lot();
    assert!(handle.load_bytes(ILL_WORKER));
    handle
}

/// Plan Task 9: a worker at work, a well housemate and furniture read no
/// sick day.
#[test]
fn sick_day_of_is_empty_when_working_and_for_furniture() {
    let mut handle = SimHandle::from_lot();
    let day = u64::from(handle.sim.world().resource::<Content>().0.tuning.day_ticks);
    let (people, furniture) = housemates_and_furniture(&handle);
    let worker = (0..2 * day)
        .find_map(|_| {
            handle.tick();
            people
                .iter()
                .copied()
                .find(|index| handle.go_to_work_status(*index).first() == Some(&4.0))
        })
        .expect("a shipped worker reaches work within two days");
    assert!(handle.sick_day_of(worker).is_empty(), "at work");
    for person in &people {
        assert!(handle.sick_day_of(*person).is_empty(), "{person}");
    }
    assert!(handle.sick_day_of(furniture).is_empty(), "furniture");
    assert!(handle.sick_day_of(u32::MAX).is_empty(), "no entity");
}

/// Plan Task 9: kept home reads `[1, start, end]` from the start; after the
/// shift settles it reads `[2, score, base]`, the score being the share of
/// the full shift's base.
#[test]
fn sick_day_of_reports_home_then_settled() {
    let mut handle = ill_worker();
    assert!(handle.sick_day_of(WORKER).is_empty(), "before the start");
    run_to(&mut handle, START);
    assert_eq!(
        handle.sick_day_of(WORKER),
        vec![1.0, START as f64, END as f64, 2.0]
    );
    run_to(&mut handle, END + 1);
    let read = handle.sick_day_of(WORKER);
    assert_eq!(read.len(), 4, "{read:?}");
    assert_eq!(read[0], 2.0);
    assert_eq!(read[3], 2.0, "the flu that kept them home");
    let (score, base) = (read[1] as f32, read[2] as f32);
    assert!(base > 0.0, "{read:?}");
    let share = handle.sick_day_score_share();
    assert_eq!(score, (base * share).clamp(0.0, 100.0));
}

/// Plan Task 9: Go to work reads code 7 with the shift's start and end
/// while the worker is kept home.
#[test]
fn go_to_work_status_reports_a_sick_day() {
    let mut handle = ill_worker();
    run_to(&mut handle, START);
    let window = f64::from(handle.go_to_work_window_ticks());
    assert_eq!(
        handle.go_to_work_status(WORKER),
        vec![7.0, START as f64, END as f64, START as f64 - window]
    );
}

/// Plan Task 9: the share comes from the compiled illness table: 0.5 on
/// shipped content and any other value on hand-made content.
#[test]
fn sick_day_score_share_reads_the_tuning() {
    let mut handle = SimHandle::from_lot();
    assert_eq!(handle.sick_day_score_share(), 0.5);
    let mut pack = handle.sim.world().resource::<Content>().0.clone();
    pack.illness.sick_day_score_share = 0.375;
    handle
        .sim
        .world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
    assert_eq!(handle.sick_day_score_share(), 0.375);
}

/// Plan Task 11: the sick-day replay's world hash, the same natively and in
/// the browser build. `web/tests/sick-day-wasm.test.ts` runs the same
/// scenario and holds the same constant ([L13]).
// Updated from main drift after PR #382 (e0b5ef69c), PR #392 (3d11ca2ad), 2x walk pace,
// and autonomous card-game/gathering tuning (#394/#396/#397); verified settled >= 2.
const SICK_DAY_REPLAY_GOLDEN: u64 = 14_485_237_170_772_741_391;

/// Plan Task 11: the shipped household, a 10-day flu for the shipped worker
/// from tick 0 through the admin panel, then 14 game days. The flu keeps
/// the worker home for at least two shifts, checked before the hash.
#[test]
fn shipped_worker_sick_day_replay_matches_its_golden_vector() {
    let mut handle = SimHandle::from_lot();
    let worker = handle.sim_id_of(34);
    assert_eq!(worker, 0, "entity 34 is the shipped worker");
    assert_eq!(handle.admin_begin(), 0);
    let start = AdminEdit::StartIllness {
        sim: worker,
        kind: FLU,
        length_days: 10,
        elapsed_minutes: 0,
    };
    let bytes = postcard::to_allocvec(&SimCommand::Admin(Box::new(AdminChange {
        edits: vec![start],
    })))
    .unwrap();
    assert_eq!(handle.admin_apply(&bytes), vec![1, 0, 0, 1]);
    handle.admin_end();
    let day = handle.sim.world().resource::<Content>().0.tuning.day_ticks;
    for _ in 0..14 * day {
        handle.tick();
    }
    let settled = handle
        .sim
        .save_snapshot_v38()
        .sick_days
        .iter()
        .filter(|row| row.sim.0 == worker)
        .count();
    assert!(settled >= 2, "{settled} sick days settled");
    assert_eq!(handle.world_hash(), SICK_DAY_REPLAY_GOLDEN);
}

/// Ends the worker's illness through the admin panel, as the Illness
/// section's End illness button does.
fn end_illness(handle: &mut SimHandle) {
    let sim = handle.sim_id_of(WORKER);
    assert_eq!(handle.admin_begin(), 0);
    let bytes = postcard::to_allocvec(&SimCommand::Admin(Box::new(AdminChange {
        edits: vec![AdminEdit::EndIllness { sim }],
    })))
    .unwrap();
    assert_eq!(handle.admin_apply(&bytes), vec![1, 0, 0, 1]);
    handle.admin_end();
}

/// The ill worker kept home at the shift's start: still at the flu's peak,
/// or, when `well`, with the flu ended through the admin panel straight
/// after the decision, so the mark stands for a worker who walks at the
/// ordinary pace.
fn kept_home_at_start(well: bool) -> SimHandle {
    let mut handle = ill_worker();
    run_to(&mut handle, START);
    if well {
        end_illness(&mut handle);
        assert!(handle.illness_of(WORKER).is_empty(), "the flu ended");
    } else {
        assert_eq!(handle.illness_of(WORKER)[0], f64::from(FLU));
    }
    assert_eq!(handle.sick_day_of(WORKER)[0], 1.0, "kept home");
    handle
}

/// The worker's last settled shift.
fn last_outcome(handle: &SimHandle) -> terri_core::save_v17::SavedShiftOutcome {
    let sim = handle.sim_id_of(WORKER);
    handle
        .sim
        .world()
        .resource::<terri_sim::attendance::Attendance>()
        .outcomes
        .iter()
        .rev()
        .find(|outcome| outcome.sim == sim)
        .cloned()
        .expect("the shift settled")
}

/// Whether `estimate` is within 5% of `measured`, the accuracy the Go to
/// work line needs.
fn within_five_percent(estimate: u64, measured: u64) -> bool {
    estimate.abs_diff(measured) * 20 <= measured
}

/// The Go to work estimate against a real walk and a real settlement: the
/// worker kept home at the start, sent `sent_after` minutes into the shift,
/// and the same worker left home. Returns the measured minutes of the walk.
fn estimate_matches_the_real_shift(well: bool, sent_after: u64) -> u64 {
    let mut handle = kept_home_at_start(well);
    run_to(&mut handle, START + sent_after);
    let estimate = handle.go_to_work_estimate_of(WORKER);
    assert_eq!(estimate.len(), 4, "{estimate:?}");
    let sent = now(&handle);
    let arrival = estimate[0] as u64;
    assert!(arrival > sent && arrival < END, "{estimate:?}");

    assert!(handle.go_to_work(WORKER));
    // Each minute of the walk, the read gives the arrival still expected.
    let mut on_the_way = Vec::new();
    while handle.go_to_work_status(WORKER).first() != Some(&4.0) {
        handle.tick();
        assert!(now(&handle) < END, "the worker reached work");
        let read = handle.go_to_work_estimate_of(WORKER);
        if handle.go_to_work_status(WORKER).first() == Some(&5.0) {
            on_the_way.push((now(&handle), read[0] as u64));
        }
    }
    let arrived = now(&handle);
    if !well {
        assert_eq!(
            handle.illness_of(WORKER)[0],
            f64::from(FLU),
            "still ill on arrival"
        );
    }
    let walked = arrived - sent;
    assert!(
        within_five_percent(arrival - sent, walked),
        "estimated {} minutes, walked {walked}",
        arrival - sent
    );
    // With no doorway to wait at, the replay is the walk to the minute.
    assert_eq!(arrival, arrived, "the arrival to the minute");
    assert!(!on_the_way.is_empty());
    for (tick, expected) in on_the_way {
        assert!(
            within_five_percent(expected - tick, arrived - tick),
            "at {tick}: expected {expected}, arrived {arrived}"
        );
    }

    // The late shift's pay and points, as settled.
    run_to(&mut handle, END + 1);
    let late = last_outcome(&handle);
    assert!(late.worked_minutes > 0.0, "a late shift, not a sick day");
    assert_eq!(estimate[1], late.pay_cents as f64, "pay");
    assert_eq!(
        estimate[2],
        f64::from((late.base_score - late.score).round()),
        "points off for arriving late"
    );

    // The same worker left home: a sick day. The settlement reads the
    // shift's score again when the shift ends, so the figure read at the
    // start can drift from the settled one as the score's inputs change over
    // the shift. Read in the shift's last minute, it is the settled figure.
    let mut home = kept_home_at_start(well);
    run_to(&mut home, END - 1);
    let last_minute = home.go_to_work_estimate_of(WORKER);
    assert_eq!(last_minute.len(), 4, "{last_minute:?}");
    run_to(&mut home, END + 1);
    let read = home.sick_day_of(WORKER);
    assert_eq!(read[0], 2.0, "{read:?}");
    let (counted, base) = (read[1] as f32, read[2] as f32);
    let settled = f64::from((base - counted).round());
    assert_eq!(last_minute[3], settled, "points off for staying home");
    assert!(
        (estimate[3] - settled).abs() <= STAY_HOME_DRIFT,
        "read at the start {}, settled {settled}",
        estimate[3]
    );
    walked
}

/// How far the points for staying home read at the start may be from the
/// settled ones on this fixture. The mood term alone spans 20 points of the
/// shift's score, so in general the drift can reach 10 points; here it is
/// 1.
const STAY_HOME_DRIFT: f64 = 1.0;

/// Illness slice 2, the sick-day orders: the read the Go to work line shows
/// is the simulation's own figure for a worker walking at the flu's pace.
#[test]
fn go_to_work_estimate_matches_a_real_walk_and_shift_at_flu_pace() {
    let ill = estimate_matches_the_real_shift(false, 0);
    let well = estimate_matches_the_real_shift(true, 0);
    assert!(ill > well, "the flu walks slower: {ill} against {well}");
    // Sent 150 minutes in, the worker misses more than the 120 minutes a
    // shift forgives, so arriving late costs points.
    estimate_matches_the_real_shift(false, 150);
    estimate_matches_the_real_shift(true, 150);
}

/// A worker sent too late to arrive before the end works no minute, so the
/// shift settles as a sick day: no pay, and arriving costs what staying home
/// does.
#[test]
fn go_to_work_estimate_after_the_end_is_a_sick_day() {
    let mut handle = kept_home_at_start(false);
    run_to(&mut handle, END - 10);
    let estimate = handle.go_to_work_estimate_of(WORKER);
    assert_eq!(estimate.len(), 4, "{estimate:?}");
    assert!(estimate[0] > END as f64, "{estimate:?}");
    assert_eq!(estimate[1], 0.0, "no pay");
    assert_eq!(estimate[2], estimate[3], "the sick day's points");
    assert!(handle.go_to_work(WORKER));
    run_to(&mut handle, END + 1);
    assert_eq!(last_outcome(&handle).pay_cents, 0);
    assert_eq!(handle.sick_day_of(WORKER)[0], 2.0, "a sick day");
}

/// The estimate is empty before the shift starts, for a worker who has
/// worked a minute, and for anything but a person.
#[test]
fn go_to_work_estimate_is_empty_without_a_sick_day() {
    let mut handle = ill_worker();
    assert!(handle.go_to_work_estimate_of(WORKER).is_empty(), "before");
    run_to(&mut handle, START);
    assert_eq!(handle.go_to_work_estimate_of(WORKER).len(), 4);
    assert!(handle.go_to_work(WORKER));
    while handle.go_to_work_status(WORKER).first() != Some(&4.0) {
        handle.tick();
    }
    handle.tick();
    handle.tick();
    assert!(handle.go_to_work_estimate_of(WORKER).is_empty(), "working");
    let (_, furniture) = housemates_and_furniture(&handle);
    assert!(handle.go_to_work_estimate_of(furniture).is_empty());
    assert!(handle.go_to_work_estimate_of(u32::MAX).is_empty());
}

/// The estimate for the ill worker 150 minutes into the kept-home shift:
/// arrival tick, pay in cents, points for arriving late and for staying
/// home. `web/tests/sick-day-wasm.test.ts` reads the same through the
/// release wasm and holds the same constants ([L13]).
const ESTIMATE_SENT_AFTER: u64 = 150;
// Updated for 2x walk pace (#394/#396/#397): earlier arrival, higher pay, fewer late points.
const GO_TO_WORK_ESTIMATE: [f64; 4] = [10_619.0, 11_287.0, 10.0, 17.0];

#[test]
fn go_to_work_estimate_matches_in_the_browser_build() {
    let mut handle = kept_home_at_start(false);
    run_to(&mut handle, START + ESTIMATE_SENT_AFTER);
    assert_eq!(handle.go_to_work_estimate_of(WORKER), GO_TO_WORK_ESTIMATE);
}
