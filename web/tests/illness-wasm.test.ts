// Illness through the released wasm and the bridge (issue 380, [IL-calls] in
// docs/specs/2026-11-28-illness.md). The native cases are in
// crates/terri-wasm/src/illness_boundary_tests.rs; these repeat the kind, day
// and stage reads, and the setting, through the build that ships.
import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import init, { SimHandle } from '../src/wasm/terri_wasm.js';
import { SimBridge } from '../src/bridge.js';

/** The shipped tuning's flu code. */
const FLU = 2;

/**
 * The cross-target golden ([L13]): the same scenario and constant as
 * `shipped_household_illness_replay_matches_its_golden_vector` in
 * crates/terri-wasm/src/illness_boundary_tests.rs.
 */
// Updated for PR #382 + PR #392 + #394 autonomous card game (fires once around Day 26; chair comfort and personality scaling).
const ILLNESS_REPLAY_GOLDEN = 6577587813647234720n;

let memory: WebAssembly.Memory;
beforeAll(async () => {
  memory = (await init({ module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm') })).memory;
});

/** Run `body` on a fresh game and free it afterwards. */
function withGame<T>(body: (sim: SimBridge) => T): T {
  const handle = SimHandle.from_lot();
  try { return body(new SimBridge(handle, memory)); } finally { handle.free(); }
}

/**
 * The `nth` living housemate in entity index order, as the native tests list
 * them, with its `SimId` and entity index.
 */
function housemate(sim: SimBridge, nth: number): { sim: number; index: number } {
  const people = Array.from(sim.ids())
    .sort((a, b) => a - b)
    .flatMap(index => {
      const id = sim.simIdOf(index);
      return id === null ? [] : [{ sim: id, index }];
    });
  const person = people[nth];
  if (person === undefined) throw new Error(`the shipped lot has a housemate ${nth}`);
  return person;
}

/** The first living housemate's `SimId` and entity index. */
function firstHousemate(sim: SimBridge): { sim: number; index: number } {
  return housemate(sim, 0);
}

/** Gives the housemate a seven-day flu `elapsed` minutes into its course; a start replaces a current illness. */
function startFlu(sim: SimBridge, person: { sim: number }, elapsed: number, depth: number): void {
  const applied = sim.adminApply({
    edits: [{ edit: 'StartIllness', sim: person.sim, kind: FLU, length_days: 7, elapsed_minutes: elapsed }],
  });
  expect(applied).toEqual({ applied: true, depth });
}

describe('illness through the released wasm', () => {
  it("reads a kind's label by its code, and null for an unknown code", () => {
    withGame(sim => {
      expect(sim.illnessKindLabel(1)).toBe('Cold');
      expect(sim.illnessKindLabel(FLU)).toBe('Flu');
      expect(sim.illnessKindLabel(0)).toBeNull();
      expect(sim.illnessKindLabel(99)).toBeNull();
      expect(sim.illnessKindLabel(65_536 + FLU)).toBeNull();
      expect(sim.illnessKindLabel(-1)).toBeNull();
      expect(sim.illnessKindLabel(1.5)).toBeNull();
    });
  });

  it('reads nothing for a well housemate', () => {
    withGame(sim => {
      const { index } = firstHousemate(sim);
      expect(sim.illnessOf(index)).toBeNull();
      expect(sim.illnessLabelOf(index)).toBe('');
    });
  });

  it('reads the kind, the days so far and the stage', () => {
    withGame(sim => {
      const person = firstHousemate(sim);
      // A week of game time, so the course can start up to a week ago.
      const day = sim.dayTicks();
      for (let minute = 0; minute < 7 * day; minute += 1) sim.tick();
      expect(sim.adminBegin()).toBe('ok');
      startFlu(sim, person, 0, 1);
      expect(sim.illnessOf(person.index)).toEqual({ kind: FLU, daysSoFar: 0, stage: 'worsening' });
      expect(sim.illnessLabelOf(person.index)).toBe('Flu');
      startFlu(sim, person, 3 * day, 2);
      expect(sim.illnessOf(person.index)).toMatchObject({ kind: FLU, daysSoFar: 3 });
      startFlu(sim, person, 7 * day - 1, 3);
      expect(sim.illnessOf(person.index)).toEqual({ kind: FLU, daysSoFar: 6, stage: 'easing' });
      sim.adminEnd();
    });
  }, 60_000);

  it('replays a flu and a rolled illness over 28 days to the native golden hash', () => {
    withGame(sim => {
      // The second housemate, for the reason the native golden's comment gives.
      const person = housemate(sim, 1);
      expect(sim.adminBegin()).toBe('ok');
      startFlu(sim, person, 0, 1);
      sim.adminEnd();
      // The roll starts an illness for someone the panel did not touch.
      const others = [0, 2].map(nth => housemate(sim, nth).index);
      let rolled = false;
      for (let minute = 0; minute < 28 * sim.dayTicks(); minute += 1) {
        sim.tick();
        rolled ||= others.some(index => sim.illnessOf(index) !== null);
      }
      expect(rolled).toBe(true);
      expect(sim.worldHash()).toBe(ILLNESS_REPLAY_GOLDEN);
    });
  }, 180_000);

  it('stages the household setting and applies it at the drain', () => {
    withGame(sim => {
      expect(sim.commonIllnessEnabled()).toBe(true);
      expect(sim.setCommonIllnessEnabled(false)).toBe(true);
      expect(sim.commonIllnessEnabled()).toBe(true);
      sim.tick();
      expect(sim.commonIllnessEnabled()).toBe(false);
    });
  });
});
