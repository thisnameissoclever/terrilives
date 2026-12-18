// Sick days through the released wasm and the bridge (illness slice 2,
// docs/superpowers/plans/2026-11-30-illness-slice-2.md). The native cases are
// in crates/terri-wasm/src/sick_day_boundary_tests.rs; these repeat the
// sick-day reads, the Go to work state, the share and the ill walking
// measurement through the build that ships ([L13], [IL-tests] item 9).
import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import init, { SimHandle } from '../src/wasm/terri_wasm.js';
import { SimBridge } from '../src/bridge.js';

/** The shipped tuning's cold and flu codes. */
/** The shipped `sick_day_score_share` (content/tuning.toml). */
const SHIPPED_SHARE = 0.5;
const COLD = 1;
const FLU = 2;

/**
 * The schema 37 save of the shipped worker with a flu at its peak, 30 minutes
 * before a shift from tick 10,440 to 10,920; the native tests load the same
 * bytes (crates/terri-wasm/tests/fixtures/illness-v37/README.md).
 */
const ILL_WORKER = new Uint8Array(readFileSync(new URL(
  '../../crates/terri-wasm/tests/fixtures/illness-v37/worker-ill-before-shift.sav', import.meta.url)));
const WORKER = 34;
const START = 10_440;
const END = 10_920;
/** The fixture's saved tick. */
const SAVED_AT = 10_410;

/**
 * Minutes moving and tiles arrived on for a well housemate, a cold and a flu:
 * the same constants as `ill_walking_minutes_per_tile_match_in_the_browser_build`
 * in crates/terri-wasm/src/sick_day_boundary_tests.rs ([L13]).
 */
// Updated for PR #382 (e0b5ef69c), PR #392 (3d11ca2ad), and 2x walk pace (#394/#396/#397);
// CardGames stays inactive in both scenarios and pace remains strictly ordered (1.972 < 3.331 < 3.806 min/tile).
const WALKING_WELL: [number, number] = [211, 107];
const WALKING_COLD: [number, number] = [483, 145];
const WALKING_FLU: [number, number] = [548, 144];

/**
 * The cross-target golden ([L13]): the same scenario and constant as
 * `shipped_worker_sick_day_replay_matches_its_golden_vector` in
 * crates/terri-wasm/src/sick_day_boundary_tests.rs.
 */
const SICK_DAY_REPLAY_GOLDEN = 14485237170772741391n;

/**
 * The Go to work estimate for the ill worker 150 minutes into the kept-home
 * shift: the same constants as
 * `go_to_work_estimate_matches_in_the_browser_build` in
 * crates/terri-wasm/src/sick_day_boundary_tests.rs ([L13]).
 */
const ESTIMATE_SENT_AFTER = 150;
const GO_TO_WORK_ESTIMATE = { arrivalTick: 10_619, payCents: 11_287, latePoints: 10, stayHomePoints: 17 };

let memory: WebAssembly.Memory;
beforeAll(async () => {
  memory = (await init({ module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm') })).memory;
});

/** Run `body` on a fresh game and free it afterwards. */
function withGame<T>(body: (sim: SimBridge) => T): T {
  const handle = SimHandle.from_lot();
  try { return body(new SimBridge(handle, memory)); } finally { handle.free(); }
}

/** Run `body` on the ill worker's save, `minutes` after it was taken. */
function withIllWorker<T>(minutes: number, body: (sim: SimBridge) => T): T {
  return withGame(sim => {
    expect(sim.loadBytes(ILL_WORKER)).toBe(true);
    for (let minute = 0; minute < minutes; minute += 1) sim.tick();
    return body(sim);
  });
}

/**
 * The same measurement as `walking` in the native tests: the shipped
 * household two days in, its first housemate given `illness` through the
 * admin edit, then 1,200 minutes of ordinary life, counting the minutes in
 * which they moved and the whole tiles they arrived on.
 */
function walking(illness: { kind: number; lengthDays: number; elapsed: number } | null): [number, number] {
  return withGame(sim => {
    for (let minute = 0; minute < 2 * sim.dayTicks(); minute += 1) sim.tick();
    const row = Array.from(sim.simIds()).findIndex(id => id !== 0xffff_ffff);
    expect(row).toBeGreaterThanOrEqual(0);
    const id = sim.simIds()[row];
    if (illness !== null) {
      expect(sim.adminBegin()).toBe('ok');
      expect(sim.adminApply({
        edits: [{
          edit: 'StartIllness', sim: id, kind: illness.kind, length_days: illness.lengthDays,
          elapsed_minutes: illness.elapsed,
        }],
      })).toEqual({ applied: true, depth: 1 });
      sim.adminEnd();
    }
    const position = (): [number, number] => {
      expect(sim.simIds()[row]).toBe(id);
      const positions = sim.positions();
      return [positions[row * 2], positions[row * 2 + 1]];
    };
    let previous = position();
    let moving = 0;
    let tiles = 0;
    for (let minute = 0; minute < 1_200; minute += 1) {
      sim.tick();
      const now = position();
      if (now[0] !== previous[0] || now[1] !== previous[1]) {
        moving += 1;
        if (Number.isInteger(now[0]) && Number.isInteger(now[1])) tiles += 1;
      }
      previous = now;
    }
    return [moving, tiles];
  });
}

describe('sick days through the released wasm', () => {
  it('reads no sick day for a well housemate, furniture or no entity', () => {
    withGame(sim => {
      for (const index of Array.from(sim.ids())) expect(sim.sickDayOf(index)).toBeNull();
      expect(sim.sickDayOf(0xffff_ffff)).toBeNull();
      expect(sim.sickDayOf(-1)).toBeNull();
    });
  });

  it('reads kept home from the shift start, then the settled sick day', () => {
    withIllWorker(0, sim => {
      expect(sim.sickDayOf(WORKER)).toBeNull();
      for (let tick = SAVED_AT; tick < START; tick += 1) sim.tick();
      expect(sim.sickDayOf(WORKER)).toEqual({ state: 'home', startTick: START, endTick: END, kind: FLU });
      for (let tick = START; tick <= END; tick += 1) sim.tick();
      const settled = sim.sickDayOf(WORKER);
      expect(settled?.state).toBe('settled');
      if (settled?.state !== 'settled') return;
      expect(settled.base).toBeGreaterThan(0);
      expect(settled.kind).toBe(FLU);
      expect(settled.score).toBe(Math.fround(Math.min(100, Math.fround(settled.base * SHIPPED_SHARE))));
    });
  }, 60_000);

  it('reports the sick Go to work state with the shift', () => {
    withIllWorker(START - SAVED_AT, sim => {
      const status = sim.goToWorkStatus(WORKER);
      expect(status).toMatchObject({ state: 'sick', startTick: START, endTick: END });
      expect(status?.opensTick).toBeLessThan(START);
    });
  });

  it('reads the Go to work estimate the native build reads', () => {
    withIllWorker(0, sim => expect(sim.goToWorkEstimateOf(WORKER)).toBeNull());
    withIllWorker(START - SAVED_AT + ESTIMATE_SENT_AFTER, sim => {
      expect(sim.goToWorkEstimateOf(WORKER)).toEqual(GO_TO_WORK_ESTIMATE);
      expect(sim.goToWorkEstimateOf(-1)).toBeNull();
    });
  }, 60_000);

  it('walks each tile in the same minutes as natively, more slowly with a cold or the flu', () => {
    expect(walking(null)).toEqual(WALKING_WELL);
    expect(walking({ kind: COLD, lengthDays: 3, elapsed: 1_296 })).toEqual(WALKING_COLD);
    expect(walking({ kind: FLU, lengthDays: 7, elapsed: 2_520 })).toEqual(WALKING_FLU);
  }, 180_000);

  it('replays a flu that keeps the shipped worker home to the native golden hash', () => {
    withGame(sim => {
      expect(sim.simIdOf(WORKER)).toBe(0);
      expect(sim.adminBegin()).toBe('ok');
      expect(sim.adminApply({
        edits: [{ edit: 'StartIllness', sim: 0, kind: FLU, length_days: 10, elapsed_minutes: 0 }],
      })).toEqual({ applied: true, depth: 1 });
      sim.adminEnd();
      for (let minute = 0; minute < 14 * sim.dayTicks(); minute += 1) sim.tick();
      expect(sim.worldHash()).toBe(SICK_DAY_REPLAY_GOLDEN);
    });
  }, 180_000);
});
