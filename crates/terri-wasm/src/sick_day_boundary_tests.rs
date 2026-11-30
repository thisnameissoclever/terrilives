//! Illness slice 2 across the wasm boundary
//! (`docs/superpowers/plans/2026-11-30-illness-slice-2.md`): an ill
//! housemate's walking pace. `web/tests/sick-day-wasm.test.ts` repeats
//! `ill_walking_minutes_per_tile_match_in_the_browser_build` through the
//! release wasm once the browser reads exist (plan Task 9), with the same
//! constants ([L13], [IL-tests] item 9).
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
/// The counts depend on the shipped illness tuning, so they are pinned, here
/// and in the browser test, only after plan Task 10 settles it (plan global
/// constraint 11). Until then the test asserts what holds for any valid
/// tuning: a kind that slows walking makes each tile take longer.
#[test]
fn ill_walking_minutes_per_tile_match_in_the_browser_build() {
    let well = walking(None);
    let per_tile = |(moving, tiles): (u32, u32)| f64::from(moving) / f64::from(tiles);
    let pack = SimHandle::from_lot().sim.world().resource::<Content>().0;
    for (code, illness) in [(COLD, (COLD, 3, 1_296)), (FLU, (FLU, 7, 2_520))] {
        let ill = walking(Some(illness));
        let kind = pack.illness.kind(code as u16).expect("a shipped kind");
        assert!(ill.1 > 0 && well.1 > 0, "{code}: {ill:?} {well:?}");
        if kind.extra_walk_ticks > 0 {
            assert!(per_tile(ill) > per_tile(well), "{code}: {ill:?} {well:?}");
        }
    }
}
