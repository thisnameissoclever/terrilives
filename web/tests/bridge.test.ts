import { describe, it, expect, beforeAll, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import {createHash} from 'node:crypto';
import init, { SimHandle } from '../src/wasm/terri_wasm.js';
import { SimBridge } from '../src/bridge.js';
import { CURRENT_SAVE_VERSION } from '../src/storage/save-header.js';
import { buildLightField } from '../src/render/lighting.js';
import { traitsPanelState } from '../src/ui/traits-panel.js';
import { dispatch, dispatchMenuAction } from '../src/input.js';
import {
  clearCommandFeedback,
  reportCommandFeedback,
} from '../src/ui/command-feedback.js';

// wasm-pack --target web emits a `_bg.wasm` that imports a `_bg.js` glue
// module which only exists for --target bundler, so the `memory` export
// cannot be imported directly under Vite or Vitest. The WebAssembly.Memory
// is captured from what init() resolves to and injected into the bridge.
// The zero-copy contract is unaffected: this is where the memory comes
// from, not how it is read.
let wasmMemory: WebAssembly.Memory;

beforeAll(async () => {
  const wasm = await init({
    module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm'),
  });
  wasmMemory = wasm.memory;
});

describe('SimBridge', () => {
  it('loads the published V8 game save and continues through a current save', () => {
    const bytes = readFileSync('tests/fixtures/released-v8-social.sav');
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(
      'ef79c0c125faaddafa0fa7107648905164ce4740efd57045fc8b1b171213c8c1');
    expect(Array.from(bytes.subarray(0, 10))).toEqual([84, 69, 82, 82, 73, 83, 65, 86, 8, 0]);
    const firstHandle = SimHandle.from_lot();
    const restoredHandle = SimHandle.from_lot();
    const first = new SimBridge(firstHandle, wasmMemory);
    const restored = new SimBridge(restoredHandle, wasmMemory);
    try {
      expect(first.loadBytes(bytes)).toBe(true);
      for (let tick = 0; tick < 60; tick++) first.tick();
      const current = first.saveBytes();
      expect(current[8]).toBe(CURRENT_SAVE_VERSION);
      expect(restored.loadBytes(current)).toBe(true);
      expect(restored.worldHash()).toBe(first.worldHash());
      for (let tick = 0; tick < 60; tick++) {
        first.tick();
        restored.tick();
        expect(restored.worldHash()).toBe(first.worldHash());
      }
    } finally {
      firstHandle.free();
      restoredHandle.free();
    }
  });
  it('exports reading stages and physical copy identity through distinct buffers', () => {
    const bridge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(bridge.readingStages()).toHaveLength(bridge.count);
    expect(bridge.readingCopies()).toHaveLength(bridge.count);
    expect(Array.from(bridge.readingStages()).every(stage => stage === 0)).toBe(true);
    expect(Array.from(bridge.readingCopies()).every(copy => copy === 0xffffffff)).toBe(true);
    expect(bridge.loadBytes(bridge.saveBytes())).toBe(true);
    expect(Array.from(bridge.readingStages()).every(stage => stage === 0)).toBe(true);
    expect(Array.from(bridge.readingCopies()).every(copy => copy === 0xffffffff)).toBe(true);
  });

  it('exposes trait-adjusted starting satisfaction from the rebuilt simulation', () => {
    const bridge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const scores = Array.from(bridge.ids())
      .filter(entity => bridge.simName(entity).length > 0)
      .map(entity => [bridge.simName(entity), bridge.satisfactionOf(entity)])
      .sort((a, b) => String(a[0]).localeCompare(String(b[0])));
    expect(scores).toEqual([['Bill', 50], ['Casey', 52], ['Tim', 46]]);
    const saved = bridge.saveBytes();
    expect(bridge.loadBytes(saved)).toBe(true);
    for (const entity of bridge.ids()) {
      const expected = scores.find(row => row[0] === bridge.simName(entity));
      if (expected) expect(bridge.satisfactionOf(entity)).toBe(expected[1]);
    }
  });

  it('refreshes aligned dish views after save/load replaces WASM memory', () => {
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    const saved = bridge.saveBytes();
    expect(bridge.carriedDishes()).toHaveLength(bridge.count);
    expect(Array.from(bridge.carriedDishes()).every(count => count === 0)).toBe(true);
    expect(handle.load_bytes(saved)).toBe(true);
    expect(bridge.carriedDishes().buffer).toBe(wasmMemory.buffer);
    expect(bridge.dirtyDishes()).toHaveLength(bridge.count);
    expect(bridge.mealPortions()).toHaveLength(bridge.count);
  });
  it('enables death by default and preserves a saved off command', () => {
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    expect(bridge.deathEnabled()).toBe(true);
    expect(bridge.setDeathEnabled(false)).toBe(true);
    expect(bridge.deathEnabled()).toBe(true);
    bridge.flushCommands();
    expect(bridge.deathEnabled()).toBe(false);
    const saved = handle.save_bytes();
    bridge.setDeathEnabled(true);
    bridge.flushCommands();
    expect(bridge.deathEnabled()).toBe(true);
    expect(handle.load_bytes(saved)).toBe(true);
    expect(bridge.deathEnabled()).toBe(false);
  });

  it('keeps type, model and description aligned across the catalogue, placed objects and load', () => {
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    const saved = handle.save_bytes();
    const catalogue = bridge.catalogue();
    const ids = Array.from(bridge.ids().subarray(0, bridge.count));
    expect(catalogue).toHaveLength(34);
    // Issue 250: the yard furniture is sold under its own room and placed nowhere at the start.
    const yard = catalogue.filter(item => item.model?.rooms.includes('yard'));
    expect(yard.map(item => item.name)).toEqual(['Pool lounger', 'Patio umbrella', 'Pool', 'Pool']);
    expect(yard.filter(item => item.name === 'Pool').map(item => item.model?.id))
      .toEqual(['pool_above_ground_3x4', 'pool_in_ground_5x7']);
    const placedModels = ids.map(id => bridge.objectModel(id)?.id).filter(id => id !== undefined);
    expect(placedModels.length).toBeGreaterThan(0);
    expect(placedModels.filter(id => yard.some(item => item.model?.id === id))).toEqual([]);
    for (const item of catalogue) {
      expect(item.details?.modelName.trim().length).toBeGreaterThan(0);
      expect(item.details?.description.length).toBeGreaterThan(10);
      const entity = ids.find(id => bridge.objectModel(id)?.id === item.model?.id);
      expect(item.model?.id).toBeTruthy();
      if (entity !== undefined) expect(bridge.objectDetails(entity)).toEqual(item.details);
    }
    expect(bridge.objectDetails(-1)).toBeUndefined();
    expect(bridge.objectDetails(0.5)).toBeUndefined();
    expect(bridge.objectDetails(0xffffffff)).toBeUndefined();
    expect(handle.save_bytes()).toEqual(saved);
    expect(handle.load_bytes(saved)).toBe(true);
    expect(bridge.catalogue()).toEqual(catalogue);
    handle.free();
  });
  it('keeps enabled and disabled presentation lighting out of the world hash', () => {
    const enabledHandle = SimHandle.from_lot();
    const disabledHandle = SimHandle.from_lot();
    const enabled = new SimBridge(enabledHandle, wasmMemory);
    const disabled = new SimBridge(disabledHandle, wasmMemory);
    const width = enabledHandle.lot_width();
    const height = enabledHandle.lot_height();
    expect(disabledHandle.lot_width()).toBe(width);
    expect(disabledHandle.lot_height()).toBe(height);
    let sawEnabledPool = false;

    for (let tick = 0; tick < 20; tick += 1) {
      enabled.tick();
      const enabledField = buildLightField(
        enabled,
        width,
        height,
        enabled.wallTiles(),
        true,
        enabled.wallEdges(),
      );
      sawEnabledPool ||= enabledField.values.some((value) => value > 0);

      disabled.tick();
      const disabledField = buildLightField(
        disabled,
        width,
        height,
        disabled.wallTiles(),
        false,
        disabled.wallEdges(),
      );
      expect(disabledField.values.every((value) => value === 0)).toBe(true);
    }

    expect(sawEnabledPool).toBe(true);
    expect(enabled.worldHash()).toBe(disabled.worldHash());
  });

  it('reads spawned positions without copying', () => {
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnObject(4, 5, 'fridge');
    bridge.spawnAgent(1, 2, 50);

    expect(bridge.count).toBe(2);
    const pos = bridge.positions();
    expect(pos.length).toBe(4);
    expect(pos[0]).toBe(4);
    expect(pos[1]).toBe(5);
    expect(pos[2]).toBe(1);
    expect(pos[3]).toBe(2);
    // Zero copy means the view aliases WASM linear memory rather than
    // owning a snapshot of it. Anything that copied would fail here.
    expect(pos.buffer).toBe(wasmMemory.buffer);
  });

  it('tags agents and objects distinctly', () => {
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnObject(4, 5, 'fridge');
    bridge.spawnAgent(1, 2, 50);
    const kinds = bridge.kinds();
    expect(kinds[0]).toBe(1);
    expect(kinds[1]).toBe(0);
  });

  it('reads the trait library through release wasm and words a real person with it', () => {
    // [TL-panel], end to end: the three startup columns come from the real
    // module, and the panel's pure state function is fed a real household
    // member rather than a hand-built Float32Array.
    const bridge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const library = {
      labels: bridge.traitLabels(),
      kinds: bridge.traitKinds(),
      descriptions: bridge.traitDescriptions(),
    };
    expect(library.labels).toHaveLength(15);
    expect(library.kinds).toHaveLength(15);
    expect(library.descriptions).toHaveLength(15);
    expect(library.labels[3]).toBe('Bookworm');
    expect(library.descriptions[3]).toBe('Likes reading; starts life satisfaction 2 points higher.');

    const ids = Array.from(bridge.ids());
    const tim = ids.find((id) => bridge.simName(id) === 'Tim');
    expect(tim).toBeDefined();
    const state = traitsPanelState(
      { selectedIndex: () => tim ?? null, traitsOf: (entity) => bridge.traitsOf(entity) },
      library,
    );
    expect(state).toEqual({
      kind: 'ready',
      traits: [
        {
          key: 2,
          label: 'Low spirits',
          description: 'Less activity satisfaction; correspondence helps; starts 6 points lower.',
          state: 'Severity 60%',
        },
        { key: 3, label: 'Bookworm', description: 'Likes reading; starts life satisfaction 2 points higher.', state: '' },
        {
          key: 11,
          label: 'Out of shape',
          description: 'Gets less from a workout at first, and gets fitter with every attempt.',
          state: 'Skill 42%',
        },
      ],
    });
  });

  it('exposes aligned stable Sim ids for public people with a sentinel for objects', () => {
    const bridge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const before = Array.from(bridge.simIds());
    expect(before.filter((id) => id !== 0xffff_ffff)).toEqual([0, 1, 2]);
    expect(bridge.simIds().buffer).toBe(wasmMemory.buffer);

    bridge.spawnAgent(1, 1, 50);
    const after = bridge.simIds();
    expect(after.at(-1)).toBe(3);
    expect(Array.from(after)).not.toEqual(Array.from(bridge.ids()));
    expect(Array.from(after)).not.toEqual(Array.from(bridge.kinds()));
  });

  it('exposes exact authored shower sound state across release-wasm growth', () => {
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    expect(bridge.spawnObject(4, 5, 'shower')).toBe(true);
    bridge.spawnAgent(3, 5, 50);

    const ids = bridge.ids();
    const kinds = bridge.kinds();
    const objectRow = Array.from(kinds).indexOf(1);
    const agentRow = Array.from(kinds).indexOf(0);
    const objectId = ids[objectRow];
    const agentId = ids[agentRow];
    expect(objectRow).toBeGreaterThanOrEqual(0);
    expect(agentRow).toBeGreaterThanOrEqual(0);
    expect(bridge.useObject(agentId, objectId, 0)).toBe(true);

    let activeRow = -1;
    for (let tick = 0; tick < 80; tick += 1) {
      bridge.tick();
      activeRow = Array.from(bridge.ids()).indexOf(agentId);
      if (activeRow >= 0 && bridge.soundActions()[activeRow] === 1) break;
    }

    expect(activeRow).toBeGreaterThanOrEqual(0);
    expect([
      bridge.soundActions()[activeRow],
      bridge.soundSources()[activeRow],
    ]).toEqual([1, objectId]);
    expect([
      bridge.soundActions()[objectRow],
      bridge.soundSources()[objectRow],
    ]).toEqual([0, 0xffff_ffff]);

    const heldActions = bridge.soundActions();
    const heldSources = bridge.soundSources();
    const bufferBeforeGrowth = wasmMemory.buffer;
    wasmMemory.grow(1);
    expect(wasmMemory.buffer).not.toBe(bufferBeforeGrowth);
    expect(heldActions.length).toBe(0);
    expect(heldSources.length).toBe(0);

    activeRow = Array.from(bridge.ids()).indexOf(agentId);
    expect([
      bridge.soundActions()[activeRow],
      bridge.soundSources()[activeRow],
    ]).toEqual([1, objectId]);
    expect(bridge.soundActions().buffer).toBe(wasmMemory.buffer);
    expect(bridge.soundSources().buffer).toBe(wasmMemory.buffer);
  });

  it('exposes content-derived footprint axes for every render row', () => {
    // The 2x1 and 2x2 shipped beds make each axis non-constant and make the
    // two columns differ. The 1x1 fridge and agent pin the row-wise default.
    // This fails for swapped axes, a constant-one fill, or a sibling pointer.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    expect(bridge.spawnObject(1, 1, 'bed')).toBe(true);
    expect(bridge.spawnObject(4, 1, 'double_bed')).toBe(true);
    expect(bridge.spawnObject(8, 1, 'fridge')).toBe(true);
    bridge.spawnAgent(11, 1, 50);

    const widths = bridge.footprintWidths();
    const depths = bridge.footprintDepths();
    expect(Array.from(widths)).toEqual([2, 2, 1, 1]);
    expect(Array.from(depths)).toEqual([1, 2, 1, 1]);
    expect(Array.from(widths)).not.toEqual(Array.from(depths));
    expect(Array.from(widths)).not.toEqual(Array.from(bridge.kinds()));
    expect(Array.from(depths)).not.toEqual(Array.from(bridge.kinds()));
    expect(widths.buffer).toBe(wasmMemory.buffer);
    expect(depths.buffer).toBe(wasmMemory.buffer);
  });

  it('carries a content-resolved sprite index per entity', () => {
    // The Rust twin is in crates/terri-wasm/src/lib.rs; this one is not
    // redundant with it for [L12]'s reason - that one is a debug build of
    // the rlib, and the artifact the page loads is the release wasm.
    //
    // The specific mistake this is written against is the one that made
    // Task 3b's screen nine identical blue diamonds: every entity
    // reaching the GPU with the same number. Two DIFFERENT objects plus a
    // sim is the smallest fixture that can see it; two of the same object
    // could not.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    expect(bridge.spawnObject(4, 5, 'fridge')).toBe(true);
    expect(bridge.spawnObject(6, 7, 'bed')).toBe(true);
    bridge.spawnAgent(1, 2, 50);

    const sprites = bridge.sprites();
    expect(sprites.length).toBe(3);
    expect(new Set(sprites).size).toBe(3);
    // A zero-copy view like every other accessor here, not a snapshot.
    expect(sprites.buffer).toBe(wasmMemory.buffer);
    // And the two objects differ from the sim as well as from each
    // other, so a sprite column filled with `sim_sprite` throughout -
    // the mutation that looks most like working code - fails.
    expect(sprites[0]).not.toBe(sprites[2]);
    expect(sprites[1]).not.toBe(sprites[2]);
  });

  it('reports all 90 ordinary starting wall edges with six explicit doorway flags', () => {
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    expect(Array.from(bridge.wallTiles())).toEqual([]);
    const packed = bridge.wallEdges();
    expect(packed).toBeDefined();
    expect(packed).toHaveLength((34 + 28 + 28) * 4);
    const expected: number[] = [];
    for (let y = 0; y < 6; y++) expected.push(0, 8, y, Number(y === 2));
    for (let x = 0; x < 16; x++) expected.push(1, x, 6, Number(x === 3 || x === 13));
    for (let y = 6; y < 12; y++) expected.push(0, 6, y, Number(y === 9));
    for (let y = 6; y < 12; y++) expected.push(0, 12, y, Number(y === 8));
    // The house's east wall with the front door's line, then its south wall
    // ([OS-walls]).
    for (let y = 0; y < 12; y++) expected.push(0, 16, y, Number(y === 2));
    for (let x = 0; x < 16; x++) expected.push(1, x, 12, 0);
    for (let y=0;y<12;y++) expected.push(0,0,y,0);
    for (let x=0;x<16;x++) expected.push(1,x,0,0);
    const rows=Array.from({length:expected.length/4},(_,index)=>expected.slice(index*4,index*4+4));
    rows.sort((a,b)=>a[0]-b[0]||a[1]-b[1]||a[2]-b[2]);
    expect(Array.from(packed!)).toEqual(rows.flat());
    const doors: string[] = [];
    let solids = 0;
    for (let offset = 0; offset < packed!.length; offset += 4) {
      const [axis, x, y, doorway] = packed!.slice(offset, offset + 4);
      if (doorway === 1) doors.push(`${axis},${x},${y}`);
      else solids++;
    }
    expect(solids).toBe(29 + 27 + 28);
    expect(doors).toEqual(['0,6,9','0,8,2','0,12,8','0,16,2','1,3,6','1,13,6']);
  });

  // [OS-yard]: the house and the yard's look cross the boundary from content.
  it("reports the house's size and the yard's look", () => {
    const bridge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(bridge.houseSize()).toEqual([16, 12]);
    expect(bridge.yardLook().map((value) => Math.round(value * 100) / 100)).toEqual([65, 2, -0.22]);
  });

  // [SEA-year] and [SEA-yard] in docs/specs/2026-10-17-seasons.md: a new game
  // starts in Spring, the season turns after seven days, and the yard's four
  // seasonal looks cross the boundary as twelve numbers, Spring first.
  it('reports the season and the yard look of each season', () => {
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    expect(bridge.seasonIndex()).toBe(0);
    const looks = bridge.seasonYardLooks();
    expect(looks).toBeInstanceOf(Float32Array);
    expect(Array.from(looks, (value) => Math.round(value * 1000) / 1000)).toEqual([
      0, 1, 0, -3, 0.98, 0.015, -6, 0.97, -0.005, 3, 0.92, 0.025,
    ]);
    // An empty room runs the same clock and content quickly: the last minute
    // of day 7 is still Spring, and the next tick begins Summer.
    const room = new SimHandle(5, 4);
    const empty = new SimBridge(room, wasmMemory);
    const week = empty.dayTicks() * 7;
    for (let tick = 0; tick < week - 1; tick++) room.tick();
    expect(empty.clockTick()).toBe(week - 1);
    expect(empty.seasonIndex()).toBe(0);
    room.tick();
    expect(empty.seasonIndex()).toBe(1);
  });

  // [OS-street]: the street's column and look, and no street without a yard.
  it("reports the street's column and look", () => {
    const bridge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(bridge.streetColumn()).toBe(19);
    expect(bridge.streetLook().map((value) => Math.round(value * 100) / 100)).toEqual([0, 0.15, -0.22]);
    expect(new SimBridge(new SimHandle(5, 4), wasmMemory).streetColumn()).toBeNull();
  });

  it('keeps edge-layout spawn validation and accepted saves intact in release WASM', () => {
    const edge = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(edge.wallEdges()).toHaveLength((34 + 28 + 28) * 4);
    const before = edge.saveBytes();
    const count = edge.count;
    // (20, 16) is just past the yard's far corner, off the lot.
    for (const [x, y] of [[0, 0], [-100, 1], [20, 16]]) {
      edge.spawnAgent(x, y, 50);
      expect(edge.count).toBe(count);
      expect(edge.saveBytes()).toEqual(before);
    }
    expect(edge.spawnObject(7, 5, 'bathtub')).toBe(false);
    expect(edge.saveBytes()).toEqual(before);
    expect(edge.spawnObject(3, 5, 'bathtub')).toBe(true);
    edge.spawnAgent(0.49, 1.49, 50);
    expect(edge.count).toBe(count + 2);
    const accepted = edge.saveBytes();
    const restored = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(restored.loadBytes(accepted)).toBe(true);
    expect(restored.saveBytes()).toEqual(accepted);

    const blank = new SimBridge(new SimHandle(4, 4), wasmMemory);
    expect(blank.wallEdges()).toEqual(new Uint32Array());
    const blankBytes = blank.saveBytes();
    blank.spawnAgent(30, 30, 50);
    expect(blank.count).toBe(0);
    expect(blank.saveBytes()).toEqual(blankBytes);
    expect(restored.loadBytes(blankBytes)).toBe(true);
    expect(restored.saveBytes()).toEqual(blankBytes);
  });

  it('rejects an unknown content id without trapping the wasm module', () => {
    // The Rust-side twin of this lives in crates/terri-wasm/src/lib.rs.
    // This one is not redundant with it, and the reason is [L12]: the
    // native test runs in a debug build, and the artifact that ships is
    // the release build wasm-pack produces. A check that exists only in
    // debug passes there and is absent here. This test runs against the
    // real released module, so it is the one that shows the check ships.
    //
    // The mutation it is written against is `expect`/`unwrap` on the
    // lookup. Note what that does to a wasm module specifically: a panic
    // unwinds into a JS exception AND leaves the instance permanently
    // trapped, so it is not one failed call, it is the end of the
    // session. The two assertions after the rejection are what tell a
    // returned `false` apart from a trap, since on a trapped module
    // every later call throws instead of returning.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    expect(bridge.spawnObject(4, 5, 'fridge')).toBe(true);

    expect(bridge.spawnObject(4, 6, 'no_such_object')).toBe(false);
    expect(bridge.count).toBe(1);

    expect(bridge.spawnObject(6, 7, 'fridge')).toBe(true);
    bridge.tick();
    expect(bridge.count).toBe(2);
  });

  it('moves an agent toward the fridge over ticks', () => {
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnObject(12, 1, 'fridge');
    bridge.spawnAgent(1, 1, 20);
    bridge.spawnObject(14, 3, 'counter');

    const startX = bridge.positions()[2];
    for (let i = 0; i < 40; i++) bridge.tick();
    const endX = bridge.positions()[2];

    expect(endX).toBeGreaterThan(startX);
  });

  it('reacquires active aquarium and bike columns after release-wasm memory growth', () => {
    const source = new SimBridge(new SimHandle(64, 64), wasmMemory);
    const bikePosition = [18.5, 19.25] as const;
    const aquariumPosition = [12, 13] as const;
    expect(source.spawnObject(...bikePosition, 'moving_box')).toBe(true);
    expect(source.spawnObject(...aquariumPosition, 'reference_shelf')).toBe(
      true,
    );
    source.spawnAgent(15, 19.25, 50);
    source.spawnAgent(9, 13, 50);

    const entityAt = (
      bridge: SimBridge,
      kind: number,
      x: number,
      y: number,
    ): number => {
      const ids = bridge.ids();
      const kinds = bridge.kinds();
      const positions = bridge.positions();
      for (let row = 0; row < bridge.count; row += 1) {
        if (
          kinds[row] === kind &&
          positions[row * 2] === x &&
          positions[row * 2 + 1] === y
        ) {
          return ids[row];
        }
      }
      throw new Error(`missing kind ${kind} at ${x},${y}`);
    };
    const rowOf = (bridge: SimBridge, entity: number): number =>
      Array.from(bridge.ids()).indexOf(entity);

    const bike = entityAt(source, 1, ...bikePosition);
    const aquarium = entityAt(source, 1, ...aquariumPosition);
    const exerciser = entityAt(source, 0, 15, 19.25);
    const watcher = entityAt(source, 0, 9, 13);
    expect(source.useObject(exerciser, bike, 0)).toBe(true);
    expect(source.useObject(watcher, aquarium, 0)).toBe(true);

    let exerciseRow = -1;
    let watchRow = -1;
    for (let tick = 0; tick < 240; tick += 1) {
      source.tick();
      exerciseRow = rowOf(source, exerciser);
      watchRow = rowOf(source, watcher);
      if (
        exerciseRow >= 0 &&
        watchRow >= 0 &&
        source.visualActions()[exerciseRow] === 6 &&
        source.visualActions()[watchRow] === 7
      ) {
        break;
      }
    }
    expect(exerciseRow).toBeGreaterThanOrEqual(0);
    expect(watchRow).toBeGreaterThanOrEqual(0);
    expect([
      source.visualActions()[exerciseRow],
      source.activities()[exerciseRow],
      source.facings()[exerciseRow],
    ]).toEqual([6, 9, 1]);
    expect([
      source.visualActions()[watchRow],
      source.activities()[watchRow],
      source.facings()[watchRow],
    ]).toEqual([7, 10, 1]);
    expect([
      source.positions()[exerciseRow * 2],
      source.positions()[exerciseRow * 2 + 1],
    ]).toEqual([...bikePosition]);
    const watchPosition = [
      source.positions()[watchRow * 2],
      source.positions()[watchRow * 2 + 1],
    ];
    expect(watchPosition).not.toEqual([...aquariumPosition]);

    const loaded = new SimBridge(new SimHandle(64, 64), wasmMemory);
    expect(loaded.loadBytes(source.saveBytes())).toBe(true);
    exerciseRow = rowOf(loaded, exerciser);
    watchRow = rowOf(loaded, watcher);
    expect(exerciseRow).toBeGreaterThanOrEqual(0);
    expect(watchRow).toBeGreaterThanOrEqual(0);

    const heldIds = loaded.ids();
    const heldPositions = loaded.positions();
    const heldPrevious = loaded.prevPositions();
    const heldActions = loaded.visualActions();
    const heldActivities = loaded.activities();
    const heldFacings = loaded.facings();
    for (let index = 0; index < 64; index += 1) {
      loaded.spawnAgent(30 + (index % 16), 30 + Math.floor(index / 16), 50);
    }
    const bufferBeforeForcedGrowth = wasmMemory.buffer;
    wasmMemory.grow(1);
    expect(wasmMemory.buffer).not.toBe(bufferBeforeForcedGrowth);
    for (const view of [
      heldIds,
      heldPositions,
      heldPrevious,
      heldActions,
      heldActivities,
      heldFacings,
    ]) {
      expect(view.length).toBe(0);
    }

    exerciseRow = rowOf(loaded, exerciser);
    watchRow = rowOf(loaded, watcher);
    const positions = loaded.positions();
    const previous = loaded.prevPositions();
    const actions = loaded.visualActions();
    const activities = loaded.activities();
    const facings = loaded.facings();
    expect([actions[exerciseRow], activities[exerciseRow], facings[exerciseRow]])
      .toEqual([6, 9, 1]);
    expect([positions[exerciseRow * 2], positions[exerciseRow * 2 + 1]])
      .toEqual([...bikePosition]);
    expect([
      previous[exerciseRow * 2],
      previous[exerciseRow * 2 + 1],
    ]).toEqual([...bikePosition]);
    expect([actions[watchRow], activities[watchRow], facings[watchRow]])
      .toEqual([7, 10, 1]);
    expect([positions[watchRow * 2], positions[watchRow * 2 + 1]])
      .toEqual(watchPosition);
    expect([previous[watchRow * 2], previous[watchRow * 2 + 1]])
      .toEqual(watchPosition);
    for (const view of [positions, previous, actions, activities, facings]) {
      expect(view.buffer).toBe(wasmMemory.buffer);
    }
  });

  it('reacquires loaded reading columns after real release-wasm memory growth', () => {
    const source = new SimBridge(new SimHandle(64, 64), wasmMemory);
    expect(source.loadBytes(Uint8Array.from(readFileSync('tests/fixtures/owned-reading-seated.sav')))).toBe(true);

    const rowOf = (bridge: SimBridge, entity: number): number =>
      Array.from(bridge.ids()).indexOf(entity);
    let readerRow = -1;
    for (let tick = 0; tick < 120; tick += 1) {
      source.tick();
      readerRow = rowOf(source, 1);
      if (readerRow >= 0 && source.activities()[readerRow] === 8) {
        break;
      }
    }
    expect(readerRow).toBeGreaterThanOrEqual(0);
    expect(source.visualActions()[readerRow]).toBe(3);
    expect(source.activities()[readerRow]).toBe(8);
    expect(source.facings()[readerRow]).toBe(1);
    expect([
      source.positions()[readerRow * 2],
      source.positions()[readerRow * 2 + 1],
    ]).toEqual([11.5, 13.25]);

    const loaded = new SimBridge(new SimHandle(64, 64), wasmMemory);
    expect(loaded.loadBytes(source.saveBytes())).toBe(true);
    readerRow = rowOf(loaded, 1);
    expect(readerRow).toBeGreaterThanOrEqual(0);
    expect(loaded.visualActions()[readerRow]).toBe(3);
    expect(loaded.activities()[readerRow]).toBe(8);
    expect(loaded.facings()[readerRow]).toBe(1);
    expect([
      loaded.positions()[readerRow * 2],
      loaded.positions()[readerRow * 2 + 1],
    ]).toEqual([11.5, 13.25]);

    const heldPositions = loaded.positions();
    const heldPrevious = loaded.prevPositions();
    const heldActions = loaded.visualActions();
    const heldActivities = loaded.activities();
    const heldFacings = loaded.facings();
    const bufferBeforeGrowth = wasmMemory.buffer;
    let spawned = 0;
    while (wasmMemory.buffer === bufferBeforeGrowth && spawned < 4000) {
      loaded.spawnAgent(
        2 + (spawned % 60),
        2 + (Math.floor(spawned / 60) % 60),
        80,
      );
      spawned += 1;
    }

    expect(spawned).toBeGreaterThan(0);
    expect(wasmMemory.buffer).not.toBe(bufferBeforeGrowth);
    expect(heldPositions.length).toBe(0);
    expect(heldPrevious.length).toBe(0);
    expect(heldActions.length).toBe(0);
    expect(heldActivities.length).toBe(0);
    expect(heldFacings.length).toBe(0);

    readerRow = rowOf(loaded, 1);
    expect(readerRow).toBeGreaterThanOrEqual(0);
    const positions = loaded.positions();
    const previous = loaded.prevPositions();
    const actions = loaded.visualActions();
    const activities = loaded.activities();
    const facings = loaded.facings();
    expect([
      actions[readerRow],
      activities[readerRow],
      facings[readerRow],
    ]).toEqual([3, 8, 1]);
    expect([positions[readerRow * 2], positions[readerRow * 2 + 1]]).toEqual([
      11.5, 13.25,
    ]);
    expect([previous[readerRow * 2], previous[readerRow * 2 + 1]]).toEqual([
      11.5, 13.25,
    ]);
    for (const view of [positions, previous, actions, activities, facings]) {
      expect(view.buffer).toBe(wasmMemory.buffer);
    }
  });

  it('reacquires standing bookshelf reading after real release-wasm memory growth', () => {
    const bridge = new SimBridge(new SimHandle(24, 24), wasmMemory);
    expect(bridge.loadBytes(Uint8Array.from(readFileSync('tests/fixtures/owned-reading-standing.sav')))).toBe(true);

    const rowOf = (entity: number): number =>
      Array.from(bridge.ids()).indexOf(entity);
    let readerRow = -1;
    for (let tick = 0; tick < 160; tick += 1) {
      bridge.tick();
      readerRow = rowOf(1);
      if (readerRow >= 0 && bridge.visualActions()[readerRow] === 4) {
        break;
      }
    }
    expect(readerRow).toBeGreaterThanOrEqual(0);
    expect(bridge.visualActions()[readerRow]).toBe(4);
    expect(bridge.activities()[readerRow]).toBe(8);
    expect(bridge.facings()[readerRow]).toBe(2);
    const readerPosition = [
      bridge.positions()[readerRow * 2],
      bridge.positions()[readerRow * 2 + 1],
    ];
    expect(readerPosition).not.toEqual([11.5, 13.25]);

    const heldPositions = bridge.positions();
    const heldPrevious = bridge.prevPositions();
    const heldActions = bridge.visualActions();
    const heldActivities = bridge.activities();
    const heldFacings = bridge.facings();
    const bufferBeforeGrowth = wasmMemory.buffer;
    let spawned = 0;
    while (wasmMemory.buffer === bufferBeforeGrowth && spawned < 4000) {
      bridge.spawnAgent(
        2 + (spawned % 20),
        2 + (Math.floor(spawned / 20) % 20),
        80,
      );
      spawned += 1;
    }

    expect(spawned).toBeGreaterThan(0);
    expect(wasmMemory.buffer).not.toBe(bufferBeforeGrowth);
    expect(heldPositions.length).toBe(0);
    expect(heldPrevious.length).toBe(0);
    expect(heldActions.length).toBe(0);
    expect(heldActivities.length).toBe(0);
    expect(heldFacings.length).toBe(0);

    readerRow = rowOf(1);
    expect(readerRow).toBeGreaterThanOrEqual(0);
    const positions = bridge.positions();
    const previous = bridge.prevPositions();
    const actions = bridge.visualActions();
    const activities = bridge.activities();
    const facings = bridge.facings();
    expect([
      actions[readerRow],
      activities[readerRow],
      facings[readerRow],
    ]).toEqual([4, 8, 2]);
    expect([
      positions[readerRow * 2],
      positions[readerRow * 2 + 1],
    ]).toEqual(readerPosition);
    expect([
      previous[readerRow * 2],
      previous[readerRow * 2 + 1],
    ]).toEqual(readerPosition);
    for (const view of [positions, previous, actions, activities, facings]) {
      expect(view.buffer).toBe(wasmMemory.buffer);
    }
  });

  it('survives memory growth from many spawns', () => {
    const bridge = new SimBridge(new SimHandle(64, 64), wasmMemory);
    expect(bridge.spawnObject(4, 1, 'fridge')).toBe(true);
    bridge.spawnAgent(1, 1, 80);
    expect(bridge.spawnObject(4, 2, 'counter')).toBe(true);
    expect(bridge.useObject(1, 0, 0)).toBe(true);
    for (let i = 0; i < 120; i++) {
      bridge.tick();
      if (bridge.visualActions()[1] === 10) break;
    }
    expect(Array.from(bridge.visualActions())).toEqual([0, 10, 0]);
    expect(Array.from(bridge.facings())).toEqual([0, 3, 0]);

    // Hold the exact new views across growth. Zero-filled fresh views would
    // prove only their lengths; these non-zero sentinels also prove that each
    // post-growth pointer still addresses its own column rather than another
    // equally long render-buffer vector.
    const heldVisualActions = bridge.visualActions();
    const heldFacings = bridge.facings();
    const heldFootprintWidths = bridge.footprintWidths();
    const heldFootprintDepths = bridge.footprintDepths();
    const bufferBeforeSpawns = wasmMemory.buffer;
    let spawned = 0;
    while (spawned < 4000 || (wasmMemory.buffer === bufferBeforeSpawns && spawned < 20_000)) {
      bridge.spawnAgent(spawned % 60, Math.floor(spawned / 60) % 60, 80);
      spawned += 1;
    }
    const total = 3 + spawned;
    // Precondition, per docs/testing-protocol.md rule 4 and [L7]: this
    // test is named for surviving growth, so it must assert that growth
    // actually happened. If a future build starts with more linear memory
    // headroom, the loop continues until WASM memory grows rather than going
    // quietly green while guarding nothing.
    expect(wasmMemory.buffer).not.toBe(bufferBeforeSpawns);

    expect(heldVisualActions.length).toBe(0);
    expect(heldFacings.length).toBe(0);
    expect(heldFootprintWidths.length).toBe(0);
    expect(heldFootprintDepths.length).toBe(0);
    expect(bridge.count).toBe(total);
    // If views were cached across growth this reads zeroes or throws.
    const pos = bridge.positions();
    expect(pos.length).toBe(total * 2);
    expect(pos.some((v) => v !== 0)).toBe(true);
    const visualActions = bridge.visualActions();
    const facings = bridge.facings();
    const footprintWidths = bridge.footprintWidths();
    const footprintDepths = bridge.footprintDepths();
    expect(visualActions.length).toBe(total);
    expect(facings.length).toBe(total);
    expect(footprintWidths.length).toBe(total);
    expect(footprintDepths.length).toBe(total);
    expect(Array.from(visualActions.slice(0, 3))).toEqual([0, 10, 0]);
    expect(Array.from(facings.slice(0, 3))).toEqual([0, 3, 0]);
    expect(footprintWidths.every((value) => value === 1)).toBe(true);
    expect(footprintDepths.every((value) => value === 1)).toBe(true);
    expect(visualActions.buffer).toBe(wasmMemory.buffer);
    expect(facings.buffer).toBe(wasmMemory.buffer);
    expect(footprintWidths.buffer).toBe(wasmMemory.buffer);
    expect(footprintDepths.buffer).toBe(wasmMemory.buffer);
  });

  it('returns a usable view after growth detached an earlier one', () => {
    // The causal form of the test above. It does not merely check that
    // the bridge still works; it holds on to exactly the view a caching
    // implementation would have reused, shows that growth detached it,
    // and shows the freshly built view is correct at the same instant.
    const bridge = new SimBridge(new SimHandle(64, 64), wasmMemory);
    bridge.spawnAgent(1, 2, 50);

    const held = bridge.positions();
    expect(held.length).toBe(2);

    for (let i = 0; i < 2000; i++) {
      bridge.spawnAgent(i % 60, Math.floor(i / 60) % 60, 80);
    }

    // A typed array over a detached ArrayBuffer reports length 0. This
    // doubles as the precondition: if growth had not happened, held would
    // still read 2 and this test would fail rather than pass vacuously.
    expect(held.length).toBe(0);

    const fresh = bridge.positions();
    expect(fresh.length).toBe(4002);
    // Slot order is by entity index, so the first agent keeps slot 0.
    expect(fresh[0]).toBe(1);
    expect(fresh[1]).toBe(2);
  });

  it('loads the shipped lot through from_lot before the first tick', () => {
    // The Rust twin of this lives in crates/terri-wasm/src/lib.rs, and
    // this one is not redundant with it for [L12]'s reason: the native
    // test is a debug build of the rlib, and the artifact that ships is
    // the release wasm wasm-pack emits. Only this side runs the thing the
    // page runs.
    //
    // `from_lot` is what replaced main.ts's hardcoded 16x16 room and its
    // single hand-placed fridge. That hardcoding is the failure this test
    // exists to keep out: the game would run against none of the authored
    // content, and would look completely normal doing it.
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);

    // Nothing ticks first, on purpose: `from_lot` has to sync the render
    // buffer itself, or the opening frame draws an empty lot.
    //
    // Both kinds, counted separately. This asserted `every k === 1` until
    // M2c, when `from_lot` began spawning the household as well as the
    // furniture: the house ships 25-plus objects and a household of at
    // least three, and a lot arriving with either half missing is the
    // silent failure this test exists for - all furniture and nobody home,
    // or three sims standing in an empty field.
    const kinds = bridge.kinds();
    const objects = [...kinds].filter((k) => k === 1).length;
    const agents = [...kinds].filter((k) => k === 0).length;
    expect(objects).toBeGreaterThanOrEqual(25);
    expect(agents).toBeGreaterThanOrEqual(3);
    expect(objects + agents).toBe(bridge.count);

    const width = handle.lot_width();
    const height = handle.lot_height();
    // Non-square, which is what makes the two accessors distinguishable
    // at all; without this the checks below would pass with them swapped.
    expect(width).not.toBe(height);

    // A chair in the yard sits at an x the lot's HEIGHT would reject, so
    // the bounds below are genuinely testing x against width rather than
    // passing under either reading ([OS-grow]).
    expect(bridge.spawnObject(18, 3, 'chair')).toBe(true);
    const positions = bridge.positions();
    expect(positions.length).toBe(bridge.count * 2);
    for (let i = 0; i < bridge.count; i++) {
      expect(positions[i * 2]).toBeLessThan(width);
      expect(positions[i * 2 + 1]).toBeLessThan(height);
    }
    const xs = [...positions].filter((_, i) => i % 2 === 0);
    expect(xs.some((x) => x >= height)).toBe(true);

    // And the loaded grid is walkable: a hungry sim dropped into the
    // living space paths to something. A lot whose walls were applied to
    // every tile would satisfy every assertion above and leave the sim
    // standing still forever ([L17]).
    bridge.spawnAgent(8, 6, 20);
    const before = [...bridge.positions()];
    for (let i = 0; i < 10; i++) bridge.tick();
    expect([...bridge.positions()]).not.toEqual(before);
  });

  it('reads bounded shyness from real wasm and preserves it through saving', () => {
    const sim = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const person = Array.from(sim.ids()).find((_, row) => sim.kinds()[row] === 0)!;
    expect(sim.shynessOf(person)).toBe(89);
    const bytes = sim.saveBytes();
    expect(sim.loadBytes(bytes)).toBe(true);
    expect(sim.shynessOf(person)).toBe(89);
    expect(sim.shynessOf(0xffff_ffff)).toBeNull();
    expect(sim.shynessOf(-1)).toBeNull();
    expect(sim.shynessOf(0.5)).toBeNull();
    expect(sim.shynessOf(Number.NaN)).toBeNull();
    const debug = new SimBridge(new SimHandle(4, 4), wasmMemory);
    debug.spawnAgent(1, 1, 100);
    expect(debug.shynessOf(0)).toBe(89); // Stable person 0 receives its seeded shyness.
  });

  it('saves, restores and continues through the release wasm bridge', () => {
    const original = new SimBridge(SimHandle.from_lot(), wasmMemory);
    for (let tick = 0; tick < 173; tick++) original.tick();
    const before = original.worldHash();
    const bytes = original.saveBytes();
    expect(Array.from(bytes.slice(0, 10))).toEqual([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0]);
    const expectedEdges = original.wallEdges()!.slice();
    expect(expectedEdges).toHaveLength((34 + 28 + 28) * 4);

    const resumed = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(resumed.loadBytes(bytes)).toBe(true);
    expect(resumed.clockTick()).toBe(173);
    expect(resumed.dayTicks()).toBe(1440);
    expect(resumed.worldHash()).toBe(before);
    expect(resumed.wallEdges()).toEqual(expectedEdges);
    expect(resumed.wallTiles()).toHaveLength(0);

    for (let tick = 0; tick < 300; tick++) {
      original.tick();
      resumed.tick();
      expect(resumed.worldHash()).toBe(original.worldHash());
    }
  });

  it('restores the explicit empty edge layout without falling back to current or legacy walls', () => {
    const blank = new SimBridge(new SimHandle(4, 4), wasmMemory);
    const edgeBytes = blank.saveBytes();
    expect(Array.from(edgeBytes.slice(0, 10))).toEqual([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0]);
    expect(blank.wallEdges()).toEqual(new Uint32Array());
    const restored = new SimBridge(SimHandle.from_lot(), wasmMemory);
    expect(restored.wallEdges()).toHaveLength((34 + 28 + 28) * 4);
    expect(restored.loadBytes(edgeBytes)).toBe(true);
    expect(restored.wallEdges()).toEqual(new Uint32Array());
    expect(restored.wallTiles()).toEqual(new Uint32Array());
    expect(restored.saveBytes()).toEqual(edgeBytes);
    expect(restored.lotWidth()).toBe(4);
    expect(restored.count).toBe(0);
  });

  it('rejects current-save truncation, trailing bytes, and unsupported versions transactionally', () => {
    const source = new SimBridge(new SimHandle(4, 4), wasmMemory);
    const valid = source.saveBytes();
    expect(new DataView(valid.buffer, valid.byteOffset, valid.byteLength).getUint16(8, true)).toBe(CURRENT_SAVE_VERSION);
    const trailing = new Uint8Array(valid.length + 1);
    trailing.set(valid);
    const unsupported = [24, 25, 26, CURRENT_SAVE_VERSION + 1].map((version) => {
      const bytes = valid.slice();
      new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).setUint16(8, version, true);
      return bytes;
    });
    const invalid = [trailing, ...unsupported, ...Array.from({ length: valid.length }, (_, length) => valid.slice(0, length))];
    const live = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const before = live.saveBytes();
    const edges = live.wallEdges()!.slice();
    expect(edges).toHaveLength((34 + 28 + 28) * 4);
    for (const bytes of invalid) {
      expect(live.loadBytes(bytes)).toBe(false);
      expect(live.saveBytes()).toEqual(before);
      expect(live.wallEdges()).toEqual(edges);
    }
  });

  it('publishes the restored household roster before the first post-load tick', () => {
    const saved = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const bytes = saved.saveBytes();
    const expectedCount = saved.count;
    const expectedIds = Array.from(saved.ids());
    const expectedKinds = Array.from(saved.kinds());
    const expectedPeople = expectedIds
      .map((entity, row) => ({
        kind: expectedKinds[row],
        simId: saved.simIdOf(entity),
        name: saved.simName(entity),
      }))
      .filter((row) => row.kind === 0 && row.simId !== null);

    const restored = new SimBridge(new SimHandle(8, 8), wasmMemory);
    restored.spawnAgent(1, 1, 80);
    expect(restored.count).toBe(1);
    expect(restored.loadBytes(bytes)).toBe(true);

    // Deliberately no tick here. Load owns rebuilding the render rows, or the
    // roster would keep showing the one-agent world until time advanced.
    expect(restored.count).toBe(expectedCount);
    const restoredIds = Array.from(restored.ids());
    const restoredKinds = Array.from(restored.kinds());
    expect(restoredIds).toEqual(expectedIds);
    expect(restoredKinds).toEqual(expectedKinds);
    expect(
      restoredIds
        .map((entity, row) => ({
          kind: restoredKinds[row],
          simId: restored.simIdOf(entity),
          name: restored.simName(entity),
        }))
        .filter((row) => row.kind === 0 && row.simId !== null),
    ).toEqual(expectedPeople);
  });

  it('projects aligned mood data and restores it before the next tick', () => {
    const saved = new SimBridge(SimHandle.from_lot(), wasmMemory);
    const tim = Array.from(saved.ids()).find(
      (entity) => saved.simName(entity) === 'Tim',
    );
    expect(tim).toBeDefined();
    if (tim === undefined) throw new Error('the shipped lot houses Tim');

    const initial = saved.moodSummaryOf(tim);
    expect(initial[0]).toBe('Low');
    expect(initial).not.toContain('Mood from needs');
    saved.tick();
    const scores = Array.from(saved.moodSnapshotOf(tim));
    const labels = saved.moodSummaryOf(tim);
    const needsRow = labels.indexOf('Mood from needs');
    expect(needsRow).toBeGreaterThan(0);
    expect(scores[needsRow]).toBeCloseTo(20 / 6000, 6);
    expect(labels).toContain('Low spirits');
    expect(scores.length).toBe(labels.length);
    expect(scores.every(Number.isFinite)).toBe(true);

    const restored = new SimBridge(new SimHandle(8, 8), wasmMemory);
    expect(restored.loadBytes(saved.saveBytes())).toBe(true);
    // No tick: mood is a projection of the restored world, not a cached
    // component waiting for the next schedule pass to repair it.
    expect(Array.from(restored.moodSnapshotOf(tim))).toEqual(scores);
    expect(restored.moodSummaryOf(tim)).toEqual(labels);
    const restoredKinds = restored.kinds();
    const furniture = Array.from(restored.ids()).find(
      (_, row) => restoredKinds[row] === 1,
    );
    expect(furniture).toBeDefined();
    if (furniture === undefined) throw new Error('the shipped lot has furniture');
    expect(restored.moodSnapshotOf(furniture)).toHaveLength(0);
    expect(restored.moodSummaryOf(furniture)).toEqual([]);
    expect(restored.moodSnapshotOf(0xffff_ffff)).toHaveLength(0);
    expect(restored.moodSummaryOf(0xffff_ffff)).toEqual([]);
  });

  it('rejects corrupt save bytes without changing the live bridge', () => {
    const live = new SimBridge(SimHandle.from_lot(), wasmMemory);
    for (let tick = 0; tick < 31; tick++) live.tick();
    const before = live.saveBytes();
    const corrupt = before.slice();
    corrupt[0] ^= 1;

    expect(live.loadBytes(corrupt)).toBe(false);
    expect(live.saveBytes()).toEqual(before);
  });

  it('runs the shipped day through the boundary: Tim leaves, hides, returns paid', () => {
    // The E4 loop against REAL content through the release wasm, which
    // is the artifact the page runs ([L12]): the shipped day is 1440
    // ticks with the original office shift fixed at 360 through 840. By tick
    // 600 Tim is off the lot (AT_WORK, code 6). Outbound travel consumes shift
    // time, so payment covers the observed off-lot interval in integer cents.
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    const tim = (() => {
      for (let index = 0; index < 64; index++) {
        if (handle.sim_name(index) === 'Tim') return index;
      }
      throw new Error('the shipped lot houses Tim');
    })();

    // A new household starts with $400 ([WB-rulings] ruling 18); pay adds to it.
    const startCents = 40_000;
    expect(bridge.fundsCents()).toBe(startCents);
    expect(bridge.careerOf(tim)).toBe('Office clerk');
    // [CAL-hud]: day 1 is a Monday, and the office job runs Monday to
    // Friday (mask 31) from 06:00 for eight hours.
    expect(bridge.weekdayIndex()).toBe(0);
    const schedule = bridge.careerScheduleOf(tim)!;
    // Issue 296: the held shift is the office's standard day shift.
    expect(schedule).toEqual({ workingDays: 31, shiftStart: 360, shiftTicks: 480, kind: 0, index: 0 });
    const scheduledEnd = schedule.shiftStart + schedule.shiftTicks;
    const fullPayCents = bridge.careerReport(tim)!.pay * 100;
    // The office clerk starts at $180 a shift since issue 298's raise ([WB-wages]).
    expect(fullPayCents).toBe(18000);
    for (const hostile of [0, -1, 1.5, Number.NaN, 2 ** 32, 0xffffffff]) {
      expect(bridge.careerScheduleOf(hostile)).toBeNull();
    }
    const rowOf = (entity: number) => {
      const ids = bridge.ids();
      for (let row = 0; row < bridge.count; row++) {
        if (ids[row] === entity) return row;
      }
      throw new Error('Tim lost their render row');
    };

    let arrivedAt: number | undefined;
    for (let t = 0; t < 600; t++) {
      bridge.tick();
      if (arrivedAt === undefined && bridge.activities()[rowOf(tim)] === 6) arrivedAt = bridge.clockTick();
    }
    expect(arrivedAt).toBeGreaterThan(schedule.shiftStart);
    expect(bridge.activities()[rowOf(tim)]).toBe(6);
    expect(bridge.fundsCents()).toBe(startCents);

    let returnedAt: number | undefined;
    for (let tick = 600; tick < bridge.dayTicks(); tick++) {
      bridge.tick();
      if (bridge.activities()[rowOf(tim)] !== 6) {
        returnedAt = tick + 1;
        break;
      }
    }
    expect(returnedAt).toBeDefined();
    expect(returnedAt).toBe(scheduledEnd);
    expect(bridge.clockTick()).toBe(scheduledEnd);
    expect(bridge.activities()[rowOf(tim)]).not.toBe(6);
    const [scheduled, worked, missed, baseScore, deduction, score, paidCents, settled] = bridge.careerAttendanceOf(tim);
    expect(settled).toBe(1);
    expect(scheduled).toBe(schedule.shiftTicks);
    expect(worked).toBe(scheduledEnd - arrivedAt!);
    expect(missed).toBe(arrivedAt! - schedule.shiftStart);
    expect(worked).toBeGreaterThan(0);
    expect(worked).toBeLessThan(scheduled);
    expect(deduction).toBeCloseTo(Math.max(0, missed - 120) / 6, 4);
    expect(score).toBeCloseTo(Math.max(0, baseScore - deduction), 4);
    const expectedPay = Math.floor(fullPayCents * worked / scheduled);
    expect(paidCents).toBe(expectedPay);
    expect(Number.isInteger(paidCents)).toBe(true);
    expect(bridge.fundsCents()).toBe(startCents + expectedPay);
    expect(bridge.funds()).toBe(Math.floor((startCents + expectedPay) / 100));
    bridge.tick();
    expect(bridge.fundsCents()).toBe(startCents + expectedPay);
  });

  it("reads each person's likes and dislikes through release wasm without changing saves", () => {
    // [OA-hud]: four words per person in kind order, worded by the
    // simulation from the edges in tuning. Bill wears Fish watcher, which
    // sets the aquarium to 0.4 (Likes), and Television devotee, which sets
    // television to 0.8 (Loves).
    const handle = SimHandle.from_lot();
    try {
      const bridge = new SimBridge(handle, wasmMemory);
      expect(bridge.affinityLabels()).toEqual(['plants', 'aquarium', 'television', 'radio']);
      const ids = Array.from(bridge.ids());
      const kinds = bridge.kinds();
      const people = ids.filter((_, index) => kinds[index] === 0);
      expect(people.length).toBeGreaterThan(0);
      const bill = people.find(id => bridge.simName(id) === 'Bill');
      expect(bill).toBeDefined();
      const before = handle.save_bytes();
      const hash = bridge.worldHash();
      for (const person of people) {
        const words = bridge.affinityWordsOf(person);
        expect(words).toHaveLength(4);
        expect(words).toEqual(handle.affinity_words_of(person));
      }
      const words = bridge.affinityWordsOf(bill!)!;
      expect([words[1], words[2]]).toEqual(['Likes', 'Loves']);
      const object = ids.find((_, index) => kinds[index] !== 0)!;
      expect(object).toBeDefined();
      expect(bridge.affinityWordsOf(object)).toBeNull();
      for (const hostile of [-1, 1.5, Number.NaN, 2 ** 32, 0xffffffff]) {
        expect(bridge.affinityWordsOf(hostile)).toBeNull();
      }
      expect(handle.save_bytes()).toEqual(before);
      expect(bridge.worldHash()).toBe(hash);
    } finally { handle.free(); }
  });

  it('a shipped dinner becomes visible: hands fill, the status line reads', () => {
    // The chain's whole VISIBLE pipeline through the release artifact:
    // somewhere in the first few game days a sim starts cook_dinner,
    // its carrying row leaves the empty-hands sentinel (what the badge
    // draws from), and the status line composes from pack content
    // (what the overlay prints). Deterministic - the seed is fixed -
    // and the budget is generous because WHEN the first dinner starts
    // is the simulation's own business.
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    expect(bridge.itemKinds()).toEqual(['ingredients', 'dinner']);

    const bill = Array.from(bridge.ids()).find(id => bridge.simName(id) === "Bill")!;
    expect(bridge.useObjectFirst(bill, 0, 1)).toBe(true);
    const EMPTY_HANDS = 0xffff_ffff;
    for (let t = 0; t < 6000; t++) {
      bridge.tick();
      const carrying = bridge.carrying();
      const ids = bridge.ids();
      for (let row = 0; row < bridge.count; row++) {
        if (carrying[row] === EMPTY_HANDS) continue;
        expect(carrying[row]).toBeLessThan(2);
        const status = bridge.chainStatusOf(ids[row]);
        if (status === null || !/^Cook (breakfast|lunch|dinner)/.test(status)) continue;
        expect(status).toContain('carrying');
        return;
      }
    }
    throw new Error('nobody carried anything in six game days');
  });

  it('reproduces the native golden world hash across the wasm boundary', () => {
    // The native `world_hash_matches_its_golden_vector` in
    // crates/terri-sim/src/lib.rs claims to be a free cross-platform
    // check. It is not: it runs natively on both Windows and CI's Linux,
    // and the platform pair Task 8 actually created is native versus
    // wasm32, which nothing exercised.
    //
    // That gap is concrete, not theoretical. `FnvHasher::write_f32` calls
    // `f32::round`, which is round-half-away-from-zero in Rust and does
    // NOT map to wasm's `f32.nearest` (round-half-to-even), so rustc has
    // to emit a different code path there for wasm32. Every position and
    // every one of the seven need levels in the digest goes through it.
    //
    // Spawn order below matches the native `build_scenario` exactly: the
    // smart object first, so it holds the lower entity index, then eight
    // agents. `world_hash` keys its rows on the entity index, so the
    // order is load-bearing rather than stylistic.
    //
    // If this ever disagrees with the native constant, that is a genuine
    // finding about this project's determinism guarantees. Do not adjust
    // the constant to match; report the divergence.
    const bridge = new SimBridge(new SimHandle(24, 24), wasmMemory);
    bridge.spawnObject(18, 14, 'fridge');
    for (let i = 0; i < 8; i++) {
      bridge.spawnAgent(1 + i, 1, 30 + 5 * i);
    }
    for (let i = 0; i < 100; i++) bridge.tick();

    // Precondition, per docs/testing-protocol.md rule 5. A digest over an
    // empty world is still a digest, and it would still be stable, so
    // without this the test could agree with a constant while the
    // scenario silently built nothing.
    expect(bridge.count).toBe(9);

    // bigint, not Number. Number() coercion silently drops the low bits
    // of a u64, and the low bits are the whole point of a digest.
    //
    // Moved at Task 7's content-driven decay, together with the native
    // constant it mirrors: all seven needs now drain at the rates
    // content/needs.toml declares, so the six levels that used to hold at
    // their spawn value for all 100 ticks now fall. The digest's shape is
    // unchanged; only the values it covers moved.
    //
    // **Measured on wasm32 rather than copied from native** ([L13]) - the
    // wasm build was rebuilt with `wasm-pack build crates/terri-wasm
    // --target web --out-dir ../../web/src/wasm` FIRST, this test was then
    // run against the old constant, and the value it reported was read off
    // the failure. Skipping the rebuild reads the previous artifact and
    // measures nothing ([L8]). The two targets agree, which is a
    // measurement each time and not a guarantee: `write_f32` calls
    // `f32::round`, whose rounding mode differs from wasm's `f32.nearest`
    // on a half-way value.
    //
    // Previous values: 0x6c37_57f1_8481_75c1n (Task 6, at the
    // Hunger-to-Needs encoding change), 0xef60_1d50_4790_5825n before that.
    //
    // M1b Task 3b changed selection from Euclidean distance to A* path
    // length and this vector did NOT move, on either target. That is a
    // property of the scenario rather than of the change - one object
    // means there is nothing to rank - and it is written up as [L36]. The
    // wasm was rebuilt before this was re-run, per [L8]; skipping that
    // would have measured the previous artifact and proved nothing either
    // way.
    //
    // M1c Task 3 made selection a softmax-weighted draw rather than an
    // argmax, and this vector did NOT move on either target either. Same
    // reason as above and the same [L36]: one object means every agent
    // that has a candidate has exactly one, and a one-candidate draw has
    // one answer at every temperature and every seed. The wasm was
    // rebuilt before this was re-run.
    //
    // That is also what keeps this comparison meaningful now that
    // selection calls `exp`. `f32::exp` is a platform libm call with no
    // cross-target bit-identity guarantee, so a scenario with two live
    // candidates would put one inside the digest's causal chain and this
    // native-versus-wasm32 check could start disagreeing for a reason
    // that is not a regression. It computes `exp(0.0)` here, which is
    // exactly 1.0 everywhere. Adding a second object to this scenario
    // changes what it is exposed to.
    //
    // Correction, 2026-10-17: the paragraph above predates the wander
    // candidate. Selection now weighs every candidate, including a wander
    // candidate it always adds, through
    // `critical_choices::critical_choice_probabilities`, whose paths call
    // `f64::exp` in `autonomy`, so one object no longer means one candidate.
    // The comparison is not free of `exp` results either: `spawn_agent`
    // gives each agent a `SimId`, so each decision holds the other agents'
    // social candidates beside the wander candidate, and `f64::exp` sets
    // the weights between them. Agreement between native and wasm32 is a
    // measurement each time this test runs, not a guarantee. The fridge
    // never becomes a candidate, because both of its actions need a
    // preparation counter the scenario lacks. The later paragraphs that
    // describe agents claiming the fridge or being outbid for it predate
    // the staged snack change, and the one that says the scenario spawns
    // plain agents predates `5107826ba`; both are historical. [L36]
    // records the measurements.
    //
    // M1c Task 4 varied every interaction's length around its content
    // duration and put a 25-tick floor under it, and this vector did not
    // move on either target for a different reason again: **no agent
    // eats at all here.** The fridge is 30 tiles from the nearest agent
    // and movement covers 0.25 tiles a tick, so the first arrival is
    // around tick 121 and this runs to 100. Measured natively with a
    // probe over the 100 ticks; the wasm was rebuilt before this was
    // re-run. The scenario therefore covers decay, movement and the
    // digest, and nothing about how a sim chooses or how long it takes.
    //
    // **M1c Task 5 DID move it, and it is the first M1c change this
    // scenario could see.** [D-5] sends a sim with nothing worth doing
    // for a stroll rather than leaving it standing still, and seven of
    // these eight agents have nothing worth doing from tick one: the
    // single fridge is claimed by the lowest-indexed agent and every
    // other agent skips a reserved object, so its best score is nothing
    // at all. Those seven now wander, and fourteen of the sixteen
    // coordinates in this digest move on almost every tick.
    //
    // It also means this comparison now covers the seeded PRNG for the
    // first time - a wander destination is drawn from it - so a
    // native/wasm32 divergence in the generator or in the draw order
    // would surface here rather than nowhere.
    //
    // Measured on wasm32, not copied from native ([L13]): the wasm was
    // rebuilt with `wasm-pack build crates/terri-wasm --target web
    // --out-dir ../../web/src/wasm` FIRST, this test was run against the
    // old constant, and the reported 6505796737909387835n was read off
    // the failure. It equals the native value, which is a measurement
    // each time rather than a guarantee.
    //
    // Previous value: 0x2fc6_69ef_a725_4f2dn (Task 7's content-driven
    // decay, unmoved by M1b Task 3b and by M1c Tasks 3 and 4).
    //
    // The [C2] fix - the television gaining a `social` advert so the need
    // stops being unfillable - did NOT move it, on either target, and that
    // was predicted rather than discovered: this scenario holds one object
    // and it is the fridge, so a television advert cannot reach the digest.
    // The wasm was rebuilt before this was re-run, per [L8]; without that
    // the run reads the previous artifact and an unchanged value would mean
    // nothing either way. See the fuller note on the native constant.
    //
    // **The [C3] fix DID move it**, from 0x5a49_3ba9_f7fb_f23bn, and this
    // scenario is the one that could see it: eight agents contending for one
    // object, where the seven losers used to be told nothing was worth doing
    // and wander off. They now wait, which changes their positions AND how
    // many draws come out of the seeded PRNG. The fuller argument is on the
    // native constant in crates/terri-sim/src/lib.rs.
    //
    // **The alpha duration pass moved it again**, from
    // 0x822c_a9cd_3813_3321n. This scenario's one object is the fridge, whose
    // duration_ticks went from 15 to 30, so the agent eats for twice as long
    // and fills hunger at half the per-tick rate - both its position and its
    // need levels differ at tick 100.
    //
    // Read off the wasm32 failure after a rebuild, per [L13], not copied
    // across from native - the two agree, which is a measurement each time
    // rather than a guarantee.
    // Moved again by the needs retune, from 0xd993_6100_876c_d55an: all seven
    // decay rates were slowed and this digest includes need levels, so every
    // agent differs at tick 100. Read off the wasm32 failure after a rebuild
    // per [L13], not copied from native.
    // Moved by habituation, from 0xcb2c_8122_2251_d840n. Two real causes at
    // once: the digest gained a per-agent habituation column, and scoring now
    // scales a repeated interaction's benefit so what the eight agents choose
    // differs. Read off the wasm32 failure after a rebuild per [L13], not copied
    // from native - the two agree, which is a measurement each time.
    // Moved by M2b's balance pass, from 0xfb84_8515_2c59_2ad8n, and by ONE
    // knob: `comfort`'s decay went from 0.021 to 0.032 in content/tuning.toml,
    // so one of the seven need columns in each of the eight agent rows differs
    // from the first tick. The five-room lot and the twenty-two new objects did
    // NOT move it - this scenario builds its own 24x24 room and spawns one
    // fridge, so it never reads content/lot.toml and never sees them. Measured
    // on wasm32 after a rebuild and found equal to the native constant in
    // crates/terri-sim/src/lib.rs.
    //
    // **And `contested_score_multiplier` moved it**, from
    // 0x7e3f_cbe2_7849_036cn. Eight agents and one fridge means seven are
    // outbid every tick, and the knob decides for each of them whether
    // wanting a thing it cannot have is enough to stand still for. The
    // knob's four-point table, with the exact 1.0 control, lives with
    // the native constant in crates/terri-sim/src/lib.rs.
    //
    // **And M2d moved it again, by ENCODING**: every digest row gained a
    // SimId column (the in-band absent sentinel here - this scenario
    // spawns plain agents) and a length-prefixed relationships list
    // (empty here). The shape is the published format, so it moves even
    // with nobody talking. The two movements merged from parallel
    // branches; that value (0xb902_5674_0958_9e88n) was the MERGED
    // measurement, read off the wasm32 failure after a rebuild per
    // [L13] and equal to native.
    //
    // **And M2e PR 3 moved it by encoding once more**: every row gained
    // a trailing AtWork u64 (the out-of-band u64::MAX sentinel here -
    // nobody in this scenario holds a job) and the digest gained one
    // Funds u64 after the rows (zero here). That value was
    // 0x5feb_c18c_2efe_ac10n.
    //
    // **And M2f PR 2 the same way**: every row gained a ChainState
    // triple (chain, step, fumble - sentinel, 0 and the clean 1.0
    // here) and a Carrying u64 (sentinel here); the counter is the
    // resume state and the fumble rides in it. Read off the wasm32
    // failure after a rebuild per [L13], equal to the native constant
    // in crates/terri-sim/src/lib.rs.
    //
    // **Local idle wandering moved it by behavior**, from
    // 0x20e2_32de_f1eb_aff5n. The eight outbid agents are Restless, so the
    // radius-relative destination draws change their paths and all later
    // random choices without changing the digest encoding. This value is
    // intentionally restated rather than imported: the release-wasm run is
    // the cross-target check against the native constant.
    // Buy mode taught the digest which object each placed entity is
    // ([BM-hash]), an encoding change that moved this from
    // 0xc7bb_234c_419a_654cn. Measured on the rebuilt wasm32 module first,
    // then found equal to the native value.
    // Varied autonomy changes selection draws and hashes each person's instinct.
    // With no counter, snacks are ineligible and selection draws change.
    // Independently measured on native and rebuilt release WASM: identical.
    // The canonical empty books-v1 suffix extends the native pre-books
    // digest 8890656731713008279 to this independently measured WASM value.
    // Current creation assigns stable identities and uses weighted instinct.
    // Independently measured in native and release WASM before updating either.
    // Current rooms remove whole-lot Outside friendship and append room hash state.
    // Independently measured native and normal release Wasm on 2026-10-17.
    // Current grievance memory begins at tick 5. Its additional argument
    // eligibility draw at tick 63 changes later choices without starting a
    // fight. Measured independently on native and rebuilt release WASM.
    // V21 hashes saved base surfaces and commute direction. The independent
    // native and release WASM measurements agree on this encoding change.
    // Main's three-quarter need drain changes the scenario's need levels.
    // Independently measured on native and rebuilt release WebAssembly on
    // 2026-11-20 after integrating that balance with saved world surfaces.
    // The subject a Sim picks changes later random draws. Native and release
    // WebAssembly both produced this digest with the combined household rules.
    // Issue 359 moved it from 17435874788369320558n: topics are steered by
    // what the initiator remembers or guesses, and remembered topics join the
    // digest. The rebuilt release WebAssembly gave this value, equal to the
    // native constant measured first.
    // Faster need mood accumulation changes the hashed need mood rows from
    // the first tick. Native and rebuilt release WebAssembly independently
    // measured the new digest. The published historical digest stays pinned.
    expect(bridge.worldHash()).toBe(4738772603668028247n);
  });

  // ---- Player commands -------------------------------------------------
  //
  // Everything below runs against the RELEASE wasm the page loads, which
  // is the only reason it is not redundant with the Rust twins in
  // crates/terri-wasm/src/lib.rs. Those run in a debug build of the rlib,
  // and [L12] is this project's recorded instance of a check that exists
  // in debug and is absent from what ships. A panic here would not be one
  // failed call: it traps the module for the life of the page, so from
  // the player's side the whole game freezes with no recovery short of a
  // reload.

  it('rejects malformed command bytes without trapping the wasm module', () => {
    // **The mutation this is written against is `unwrap` on the decode.**
    // It compiles, it ships, and it survives `--release`, which is what
    // makes it worse than a `debug_assert!` rather than better.
    //
    // Six shapes, because they fail at different points in the decoder.
    // The last is a VALID command with junk after it: rejected rather
    // than silently accepted as its prefix, or the format is ambiguous
    // the day somebody concatenates two commands and expects both.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnAgent(1, 1, 80);

    const malformed: [string, number[]][] = [
      ['empty', []],
      // This row read `[0x04, 0x00]` until TalkTo became variant 4 and
      // quietly turned it into a TRUNCATED VALID variant - still red,
      // but no longer testing what its label said; the same happened at
      // `[0x05, 0x00]` when UseObjectFirst became variant 5. The
      // unknown-variant case has to track the enum's edge to keep
      // meaning itself.
      // And `[0x07, 0x00]` became a truncated PlaceObject, `[0x08, 0x00]` a
      // truncated SetWallEdge, `[0x09, 0x00]` a truncated BuyObject and
      // `[0x0a, 0x00]` a truncated BuildRoom, `[0x0c, 0x00]` a
      // SetColourway with no colourway, and `[0x0d, 0x00]` a truncated
      // BuyObjectInColourway. `[0x0e, 0x00]` then became a truncated
      // AddHousemate, and each later append moved the edge on to 23.
      ['variant index 23, one past the twenty-three that exist', [0x17, 0x00]],
      ['BuyObjectInColourway missing its colourway', [0x0d, 0x01, 0x02, 0x03, 0x00]],
      ['SellObject missing its object', [0x0b]],
      ['SetColourway missing its colourway', [0x0c, 0x01]],
      ['BuyObject missing its facing', [0x09, 0x01, 0x02, 0x03]],
      ['BuildRoom missing its doorway option', [0x0a, 0x01, 0x02, 0x03, 0x04]],
      // 3 is Window since [WN-state]; 4 is the first unused code.
      ['SetWallEdge with a state past the four that exist', [0x08, 0x00, 0x01, 0x02, 0x04]],
      ['variant index 0xFF', [0xff]],
      ['TalkTo missing its interaction field', [0x04, 0x03, 0x05]],
      ['UseObjectFirst missing its interaction field', [0x05, 0x03, 0x09]],
      ['TalkToFirst missing its interaction field', [0x06, 0x03, 0x05]],
      ['Select with an Option tag and no payload', [0x00, 0x01]],
      ['UseObject missing its second field', [0x01, 0x03]],
      // The OLD three-byte form, from before `UseObject` carried an
      // interaction. It has to be refused rather than read as interaction
      // 0: a wire format that accepts both lengths is two formats, and a
      // command log written by either one would replay as whichever the
      // decoder guessed.
      ['UseObject with no interaction - the old three-byte form', [0x01, 0x03, 0x09]],
      ['a valid SetSpeed(2) with junk after it', [0x03, 0x02, 0xaa, 0xbb]],
    ];
    for (const [what, bytes] of malformed) {
      expect(
        bridge.enqueueCommand(new Uint8Array(bytes)),
        `accepted ${what}`,
      ).toBe(false);
    }

    // The module is still alive, and these are what tell a returned
    // `false` apart from a trap: on a trapped instance every later call
    // throws instead of returning. A well-formed command after the six
    // bad ones is also the counterfactual - without it, an
    // `enqueue_command` that refused everything would pass every
    // assertion above.
    expect(bridge.select(0)).toBe(true);
    bridge.tick();
    expect(bridge.selectedIndex()).toBe(0);
    expect(bridge.count).toBe(1);
  });

  it('carries a selection into the simulation and reads it back out', () => {
    // [D-5]'s round trip. Selection is simulation state, so the shell
    // asks for it with a command and reads the answer back rather than
    // remembering it - a cached copy here is exactly what makes a
    // simulation unreplayable without its UI.
    //
    // TWO sims, because "reports the only agent" and "reports the first
    // agent" both satisfy a one-agent fixture.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnAgent(1, 1, 80);
    bridge.spawnAgent(3, 1, 80);
    expect(bridge.selectedIndex()).toBe(null);

    expect(bridge.select(1)).toBe(true);
    // Staged, not applied: JavaScript never mutates the world ([D-2]).
    expect(bridge.selectedIndex()).toBe(null);
    bridge.tick();
    expect(bridge.selectedIndex()).toBe(1);

    expect(bridge.select(0)).toBe(true);
    bridge.tick();
    expect(bridge.selectedIndex()).toBe(0);

    // `null` is a different command from a stale index, not a sentinel
    // for one: only this clears.
    expect(bridge.select(null)).toBe(true);
    bridge.tick();
    expect(bridge.selectedIndex()).toBe(null);
  });

  it('applies staged input while paused without advancing simulation time', () => {
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnAgent(1, 1, 80);
    const needsBefore = bridge.needsOf(0);

    expect(bridge.select(0)).toBe(true);
    expect(bridge.selectedIndex()).toBe(null);
    bridge.flushCommands();

    expect(bridge.selectedIndex()).toBe(0);
    expect(bridge.clockTick()).toBe(0);
    expect(bridge.needsOf(0)).toEqual(needsBefore);
  });

  it.each(['pointer', 'keyboard'] as const)('preserves hundreds of %s orders and a new front order', (route) => {
    const handle = new SimHandle(8, 8);
    try {
      const bridge = new SimBridge(handle, wasmMemory);
      expect(bridge.spawnObject(4, 4, 'fridge')).toBe(true);
      bridge.spawnAgent(1, 1, 80);
      expect(bridge.select(1)).toBe(true);
      bridge.flushCommands();
      for (let order = 0; order < 513; order += 1) {
        const accepted = route === 'pointer'
          ? dispatch(bridge, { kind: 'use', agent: 1, object: 0, interaction: 0, placement: 'back' })
          : dispatchMenuAction(bridge, { kind: 'use', object: 0, interaction: 0 }, 'back');
        expect(accepted).toBe(true);
        bridge.flushCommands();
      }
      expect(bridge.queuedOrdersOf(1)).toBe(513);
      expect(dispatchMenuAction(bridge, { kind: 'use', object: 0, interaction: 1 }, 'front')).toBe(true);
      bridge.flushCommands();
      expect(bridge.queuedOrdersOf(1)).toBe(514);
      const status = {
        textContent: '',
        setAttribute: (_name: string, _value: string) => {},
        removeAttribute: (_name: string) => {},
      };
      expect(reportCommandFeedback(bridge, status)).toBe(0);
      expect(status.textContent).toBe('');
      const cards = bridge.actionQueueOf(1);
      expect(bridge.actionQueueOf(1, 4)).toEqual(cards.slice(0, 4));
      expect(bridge.actionQueueOf(1, 0)).toEqual([]);
      expect(bridge.actionQueueOf(1, -1)).toEqual([]);
      expect(bridge.actionQueueOf(1, 1.5)).toEqual([]);
      expect(bridge.actionQueueOf(1, Infinity)).toEqual([]);
      expect(cards).toHaveLength(515);
      expect(cards[0]).toBe('');
      expect(cards[1]).not.toBe(cards[2]);
      expect(new Set(cards.slice(2)).size).toBe(1);
    } finally {
      handle.free();
    }
  });

  it('encodes an entity index above 127 as a multi-byte varint', () => {
    // **The only real encoding logic on this side, and the one mutation
    // that would look like working code**: an encoder that pushed the
    // index as a single byte is correct for every index below 128 and
    // silently wrong above it. 130 & 0x7f is 2, so a truncating encoder
    // does not fail - it selects a different sim, which reads as a
    // picking bug and would be looked for in the isometric maths.
    //
    // 130 rather than 128, so an off-by-one in the continuation
    // threshold is visible too.
    const bridge = new SimBridge(new SimHandle(64, 64), wasmMemory);
    for (let i = 0; i < 200; i++) bridge.spawnAgent(1 + (i % 60), 1, 80);
    expect(bridge.count).toBe(200);

    expect(bridge.select(130)).toBe(true);
    bridge.tick();
    expect(bridge.selectedIndex()).toBe(130);
  });

  it('directs a sim at an object, overriding what it chose for itself', () => {
    // [D-3] through the boundary. The sim is hungry and the two objects
    // advertise different needs. Measure its actual first choice before
    // directing it at the BED. A command that
    // agrees with autonomy proves nothing ([L36]).
    const build = () => {
      const b = new SimBridge(new SimHandle(16, 16), wasmMemory);
      expect(b.spawnObject(2, 8, 'bed')).toBe(true);
      expect(b.spawnObject(11, 8, 'fridge')).toBe(true);
      b.spawnAgent(8, 8, 0);
      expect(b.spawnObject(13, 8, 'counter')).toBe(true);
      expect(Array.from(b.needsOf(2)!)).toEqual([0, 100, 100, 100, 100, 100, 100]);
      return b;
    };

    // What the sim does when nothing tells it otherwise, measured rather
    // than assumed - without it the assertions below could be describing
    // autonomy's own choice.
    const undirected = build();
    undirected.tick();
    expect(undirected.positions()[4]).toBeGreaterThan(8);
    for (let i = 0; i < 20; i++) undirected.tick();
    const undirectedX = undirected.positions()[4];

    const bridge = build();
    bridge.tick();
    const autonomousX = bridge.positions()[4];
    expect(autonomousX).toBeGreaterThan(8);
    expect(bridge.useObject(2, 0, 0)).toBe(true);
    bridge.tick();
    expect(bridge.positions()[4]).toBeLessThan(autonomousX);
    for (let i = 0; i < 20; i++) bridge.tick();
    const directedX = bridge.positions()[4];

    expect(directedX).toBeLessThan(8);
    expect(undirectedX).toBeGreaterThan(8);
    expect(bridge.worldHash()).not.toBe(undirected.worldHash());

    // And a cancel returns it to autonomy rather than freezing it.
    expect(bridge.cancelIntents(2)).toBe(true);
    bridge.tick();
    const afterCancel = bridge.positions()[4];
    for (let i = 0; i < 60; i++) bridge.tick();
    expect(bridge.positions()[4]).not.toBe(afterCancel);
  });

  it('carries literal activity 16 for exact handwashing through release wasm', () => {
    // This reads the release artifact rebuilt before Vitest, not the native
    // rlib test. The literal is intentional: importing the Rust constant
    // would let both sides move together and prove bugger all about the wire.
    const bridge = new SimBridge(new SimHandle(8, 8), wasmMemory);
    expect(bridge.spawnObject(4, 4, 'sink')).toBe(true);
    bridge.spawnAgent(3, 4, 100);
    expect(bridge.useObject(1, 0, 0)).toBe(true);
    bridge.tick();

    expect(Array.from(bridge.activities())).toEqual([0, 16]);
    // Hand washing stands toward the basin with body-action 21 on the wire.
    expect(Array.from(bridge.visualActions())).toEqual([0, 21]);
  });

  it('sends the interaction index through to the simulation unclamped', () => {
    // **The interaction index across the RELEASE wasm the page loads**,
    // which is the only reason this is not redundant with the Rust twin in
    // `crates/terri-wasm/src/lib.rs`: that one runs against a debug rlib,
    // and [L12] is this project's recorded instance of a check present in
    // debug and absent from what ships.
    //
    // This fixture uses two objects with one interaction each. It shows the difference between an index the object has and one it does
    // not, and that is enough to rule out the dangerous wrong answer: a
    // clamp. `min(interaction, len - 1)` or a `NaN >>> 0` anywhere on the
    // path turns "the verb that is not there" into "the first verb", so the
    // two runs below would agree - and a shell bug would silently feed the
    // sim instead of doing nothing.
    //
    // 200 rather than 1, so it is also above 127 and therefore exercises the
    // multi-byte varint path. A single-byte encoder would emit
    // `[0x01, 2, 0, 0xC8]`; 0xC8 has the varint continuation bit set, so
    // postcard sees a truncated varint and rejects the whole command, and the
    // sim would go to the fridge for the wrong reason. That still fails this
    // test - the two runs would agree - but it fails as a rejected command
    // rather than as a dropped intent, which is worth knowing when it does.
    const run = (interaction: number): number => {
      const b = new SimBridge(new SimHandle(16, 16), wasmMemory);
      expect(b.spawnObject(2, 8, 'bed')).toBe(true);
      expect(b.spawnObject(11, 8, 'fridge')).toBe(true);
      b.spawnAgent(8, 8, 0);
      expect(b.spawnObject(13, 8, 'counter')).toBe(true);
      expect(Array.from(b.needsOf(2)!)).toEqual([0, 100, 100, 100, 100, 100, 100]);
      b.tick();
      const autonomousX = b.positions()[4];
      expect(autonomousX).toBeGreaterThan(8);
      expect(b.useObject(2, 0, interaction)).toBe(true);
      b.tick();
      if (interaction === 0) expect(b.positions()[4]).toBeLessThan(autonomousX);
      else expect(b.positions()[4]).toBeGreaterThan(autonomousX);
      for (let i = 0; i < 20; i++) b.tick();
      return b.positions()[4];
    };

    // Interaction 0 exists on the bed, so the sim obeys and walks WEST.
    expect(run(0)).toBeLessThan(8);
    // Interaction 200 does not, so `serve_intents` drops the intent and the
    // sim is left free to walk EAST to the fridge its hunger wanted.
    expect(run(200)).toBeGreaterThan(8);
  });

  it('directs a talk whose method bytes match the hand-written wire bytes', () => {
    // TalkTo through the RELEASE wasm, both halves per [L33]. The
    // hand-written `[0x04, 0x00, 0x01, 0x00]` restates the golden rows
    // in `command_encoding_is_pinned_by_a_golden_byte_vector` (variant
    // 4, then agent, target, interaction as varints); driving one run
    // through `talkTo` and its twin through those raw bytes and
    // demanding EQUAL world hashes pins the encoder to the wire format
    // without needing to see its output. The control run pins that the
    // command did something at all - two identically-idle runs would
    // also agree.
    //
    // Both sims spawn satisfied, so autonomy never chats on its own
    // (the full-bar rule the Rust side pins) and any conversation is
    // the command's doing.
    const build = () => {
      const b = new SimBridge(new SimHandle(16, 16), wasmMemory);
      b.spawnAgent(1, 1, 80);
      b.spawnAgent(4, 1, 80);
      return b;
    };

    const viaMethod = build();
    expect(viaMethod.talkTo(0, 1, 0)).toBe(true);
    const viaBytes = build();
    expect(
      viaBytes.enqueueCommand(new Uint8Array([0x04, 0x00, 0x01, 0x00])),
    ).toBe(true);
    const control = build();

    // Run until the ordered conversation is VISIBLE: activity 4 is
    // `talking`, and the partner-of pass must light the partner's row
    // too - the exact pixels-facing claim the indicator work exists for.
    let talking = false;
    for (let i = 0; i < 120 && !talking; i++) {
      viaMethod.tick();
      viaBytes.tick();
      control.tick();
      const activities = viaMethod.activities();
      talking = activities[0] === 4 && activities[1] === 4;
    }
    expect(
      talking,
      'the ordered talk must become a conversation both rows wear',
    ).toBe(true);

    const visualActions = viaMethod.visualActions();
    const facings = viaMethod.facings();
    expect(Array.from(visualActions)).toEqual([1, 1]);
    expect(Array.from(facings)).toEqual([1, 2]);
    expect(visualActions.buffer).toBe(wasmMemory.buffer);
    expect(facings.buffer).toBe(wasmMemory.buffer);

    expect(viaMethod.worldHash()).toBe(viaBytes.worldHash());
    expect(viaMethod.worldHash()).not.toBe(control.worldHash());
  });

  it('keeps conversation identity stable across ticks, load and real memory growth', () => {
    const handle = SimHandle.from_lot();
    const bridge = new SimBridge(handle, wasmMemory);
    try {
      const rows = () => [0, 1].map((id) => Array.from(bridge.simIds()).indexOf(id));
      const values = (column: Uint32Array) => rows().map((row) => column[row]);
      const entities = values(bridge.ids());
      expect(bridge.talkTo(entities[0], entities[1], 0)).toBe(true);
      for (let tick = 0; tick < 240; tick += 1) {
        bridge.tick();
        if (values(bridge.voiceFirsts()).every((clip) => clip !== 0xffff_ffff)) break;
      }
      expect(values(bridge.activities())).toEqual([4, 4]);
      const topics = values(bridge.conversationTopics());
      const preferences = rows().map(row => bridge.conversationPreferences()[row]);
      expect(topics[0]).toBeGreaterThan(0);
      expect(topics[1]).toBe(topics[0]);
      expect(preferences[0]).toBeGreaterThanOrEqual(0);
      expect(bridge.conversationTopics()).toHaveLength(bridge.count);
      expect(bridge.conversationPreferences()).toHaveLength(bridge.count);
      expect(values(bridge.voiceFirsts()).every((clip) => clip !== 0xffff_ffff)).toBe(true);
      const owners = bridge.conversationOwners();
      const lows = bridge.conversationEndLows();
      const highs = bridge.conversationEndHighs();
      expect(values(owners)).toEqual([0, 0]);
      const deadline = values(lows);
      expect(deadline[0]).toBeGreaterThan(0);
      expect(deadline[1]).toBe(deadline[0]);
      expect(values(highs)).toEqual([0, 0]);
      bridge.tick();
      expect(values(bridge.conversationEndLows())).toEqual(deadline);
      const saved = handle.save_bytes();
      bridge.tick();
      expect(handle.load_bytes(saved)).toBe(true);
      expect(values(bridge.conversationOwners())).toEqual([0, 0]);
      expect(values(bridge.conversationTopics())).toEqual(topics);
      expect(rows().map(row => bridge.conversationPreferences()[row])).toEqual(preferences);
      expect(values(bridge.conversationEndLows())).toEqual(deadline);
      const held = [bridge.conversationOwners(), bridge.conversationEndLows(), bridge.conversationEndHighs()];
      wasmMemory.grow(1);
      expect(held.map((view) => view.length)).toEqual([0, 0, 0]);
      expect(values(bridge.conversationOwners())).toEqual([0, 0]);
      expect(values(bridge.conversationEndLows())).toEqual(deadline);
      expect(values(bridge.conversationEndHighs())).toEqual([0, 0]);
      expect(bridge.conversationOwners().buffer).toBe(wasmMemory.buffer);
      expect(bridge.conversationEndLows().buffer).toBe(wasmMemory.buffer);
      expect(bridge.conversationEndHighs().buffer).toBe(wasmMemory.buffer);
      expect(bridge.conversationTopics().buffer).toBe(wasmMemory.buffer);
      expect(bridge.conversationPreferences().buffer).toBe(wasmMemory.buffer);
      expect(values(bridge.conversationTopics())).toEqual(topics);
    } finally { handle.free(); }
  });

  it('places a plain order first, with method bytes matching the hand-written wire bytes', () => {
    // [I-plain-order-goes-first] through the RELEASE wasm, both halves per
    // [L33]. The raw byte arrays restate the UseObjectFirst and TalkToFirst rows of
    // `command_encoding_is_pinned_by_a_golden_byte_vector`; one run through
    // the methods and its twin through those raw bytes must reach EQUAL
    // world hashes.
    //
    // The movement check uses the bed to the west and radio to the east. A radio
    // order is appended and then a bed order is placed FIRST, so the sim
    // walks WEST to the bed. The control appends the bed order instead and
    // walks EAST to the radio, which is what an encoder that emitted the
    // append variant for both would also do.
    const build = (handle = new SimHandle(16, 16)) => {
      const b = new SimBridge(handle, wasmMemory);
      expect(b.spawnObject(2, 8, 'bed')).toBe(true);
      expect(b.spawnObject(11, 8, 'radio')).toBe(true);
      b.spawnAgent(8, 8, 80);
      b.spawnAgent(8, 11, 80);
      return b;
    };

    const methodHandle = new SimHandle(16, 16);
    const wire = vi.spyOn(methodHandle, 'enqueue_confirmed_order');
    const viaMethod = build(methodHandle);
    expect(viaMethod.useObject(2, 1, 0)).toBe(true);
    expect(viaMethod.useObjectFirst(2, 0, 0)).toBe(true);
    expect(viaMethod.talkToFirst(3, 2, 0)).toBe(true);
    expect(wire.mock.calls.map(([bytes]) => Array.from(bytes))).toEqual([
      [0x01, 0x02, 0x01, 0x00],
      [0x05, 0x02, 0x00, 0x00],
      [0x06, 0x03, 0x02, 0x00],
    ]);
    wire.mockRestore();
    const viaBytes = build();
    expect(viaBytes.useObject(2, 1, 0)).toBe(true);
    expect(
      viaBytes.enqueueCommand(new Uint8Array([0x05, 0x02, 0x00, 0x00])),
    ).toBe(true);
    expect(
      viaBytes.enqueueCommand(new Uint8Array([0x06, 0x03, 0x02, 0x00])),
    ).toBe(true);
    const control = build();
    expect(control.useObject(2, 1, 0)).toBe(true);
    expect(control.useObject(2, 0, 0)).toBe(true);

    viaMethod.tick();
    viaBytes.tick();
    control.tick();
    // Check admission before the recipient arrives at the bed and falls asleep.
    expect(viaMethod.queuedOrdersOf(3)).toBe(1);
    expect(viaMethod.worldHash()).toBe(viaBytes.worldHash());

    for (let i = 1; i < 20; i++) {
      viaMethod.tick();
      viaBytes.tick();
      control.tick();
    }

    expect(viaMethod.queuedOrdersOf(2)).toBe(2);
    expect(viaMethod.positions()[4], 'the front-placed bed order wins').toBeLessThan(8);
    expect(control.positions()[4], 'an appended bed order waits').toBeGreaterThan(8);
    expect(viaMethod.worldHash()).toBe(viaBytes.worldHash());
    expect(viaMethod.worldHash()).not.toBe(control.worldHash());
  });

  it('reads a sim needs back out of the simulation, and nothing for anything else', () => {
    // The need-bar panel's whole input ([D-5]). An empty array is a
    // normal answer rather than an error: a deselected panel, a
    // just-despawned sim and a click that landed on a fridge all look
    // like this, and all three should draw no bars.
    //
    // The live sim is asserted non-empty in the same test, so "returns
    // empty" cannot be satisfied by an accessor that returns empty for
    // everything.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    expect(bridge.spawnObject(2, 2, 'fridge')).toBe(true);
    bridge.spawnAgent(1, 1, 37.5);

    const levels = bridge.needsOf(1);
    expect(levels.length).toBe(7);
    // Hunger is index 0 and is the only need spawnAgent sets; the other
    // six start satisfied. Both halves are asserted, so an array of one
    // value repeated seven times fails.
    expect(levels[0]).toBeCloseTo(37.5, 4);
    for (let i = 1; i < 7; i++) expect(levels[i]).toBeCloseTo(100, 4);

    expect(bridge.needsOf(0).length).toBe(0);
    expect(bridge.needsOf(9999).length).toBe(0);
    expect(bridge.needsOf(0xffffffff).length).toBe(0);
  });

  it('labels the need slots from the simulation, in the order it fills them', () => {
    // The panel puts name `i` on level `i`, so the two lists are a PAIR
    // and this is where the pairing crosses the boundary. A disagreement
    // between them draws seven correct numbers under seven wrong labels:
    // nothing errors, nothing looks broken, and every reading of the
    // panel is off by however far the lists have slipped. That is why
    // there is no list of seven strings in TypeScript to compare against
    // - a third copy would agree with `needNames` by construction and
    // say nothing about `needsOf`.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    const names = bridge.needNames();
    expect(names.length).toBe(7);
    expect(new Set(names).size).toBe(7);

    // `spawnAgent` sets HUNGER and leaves the other six satisfied, so the
    // levels themselves say which slot hunger is in. The label on that
    // slot has to be the one that says so.
    bridge.spawnAgent(1, 1, 12.5);
    const levels = bridge.needsOf(0);
    expect(levels.length).toBe(names.length);

    const dipped = levels.findIndex((level) => level < 100);
    expect(dipped).toBeGreaterThanOrEqual(0);
    expect(levels[dipped]).toBeCloseTo(12.5, 4);
    expect(names[dipped]).toBe('hunger');
  });

  it('reports the need ceiling and the refresh interval the content authors', () => {
    // Neither is a number the shell may invent. The ceiling is the
    // denominator every bar is drawn against, and the refresh interval is
    // `need_bar_refresh_ms` from `content/tuning.toml` - a knob somebody
    // tuning the game turns, which is why it is not a `const` in
    // TypeScript.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);

    // Behavioural rather than a literal 100: a need cannot exceed the
    // ceiling, which is the property the bars depend on. Feeding a sim
    // spawned at the top of the range must leave it there.
    const ceiling = bridge.needMax();
    expect(ceiling).toBeGreaterThan(0);
    bridge.spawnAgent(1, 1, ceiling * 10);
    expect(bridge.needsOf(0)[0]).toBeCloseTo(ceiling, 4);

    const refreshMs = bridge.needBarRefreshMs();
    expect(Number.isInteger(refreshMs)).toBe(true);
    // Zero would mean the panel reads every frame, which is the thing the
    // throttle exists to prevent; a value past a second means bars that
    // describe a decision already made.
    expect(refreshMs).toBeGreaterThan(0);
    expect(refreshMs).toBeLessThanOrEqual(1000);
  });

  it('refuses a command the wire format cannot express rather than coercing it', () => {
    // `value >>> 0` would turn -1 into 4294967295 and 3.7 into 3, so a
    // caller's mistake would arrive as a perfectly well-formed command
    // naming an entity it never meant - a click that selects the wrong
    // sim rather than one that visibly does nothing.
    //
    // The world digest is compared before and after, which is what makes
    // this a statement about the SIMULATION rather than about a return
    // value: a refusal that still queued something would move it.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnAgent(1, 1, 80);
    bridge.select(0);
    bridge.tick();
    const before = bridge.worldHash();

    expect(bridge.select(-1)).toBe(false);
    expect(bridge.select(3.7)).toBe(false);
    expect(bridge.select(2 ** 32)).toBe(false);
    expect(bridge.select(NaN)).toBe(false);
    expect(bridge.useObject(0, -5, 0)).toBe(false);
    // And the interaction index is vetted like the two beside it. Without
    // these three the field would be the one argument a caller could pass
    // anything to, and `pushVarint` would encode `NaN >>> 0` as 0 - a
    // command naming the object's FIRST interaction, which looks like it
    // worked.
    expect(bridge.useObject(0, 1, -1)).toBe(false);
    expect(bridge.useObject(0, 1, 3.7)).toBe(false);
    expect(bridge.useObject(0, 1, NaN)).toBe(false);
    expect(bridge.useObject(0, 1, 2 ** 32)).toBe(false);
    // talkTo vets all three fields by the same rule; one refusal per
    // field so a validator that skipped one is visible.
    expect(bridge.talkTo(-1, 1, 0)).toBe(false);
    expect(bridge.talkTo(0, 1.5, 0)).toBe(false);
    expect(bridge.talkTo(0, 1, NaN)).toBe(false);
    expect(bridge.cancelIntents(1.5)).toBe(false);
    expect(bridge.setSpeed(-1)).toBe(false);
    expect(bridge.setSpeed(256)).toBe(false);
    expect(bridge.setSpeed(1.5)).toBe(false);

    bridge.tick();
    // A tick with an empty queue still advances the clock, so compare
    // against a second run of the same length rather than against
    // `before` directly.
    const control = new SimBridge(new SimHandle(16, 16), wasmMemory);
    control.spawnAgent(1, 1, 80);
    control.select(0);
    control.tick();
    control.tick();
    expect(bridge.worldHash()).toBe(control.worldHash());
    expect(bridge.selectedIndex()).toBe(0);
    expect(before).not.toBe(0n);

    // And the well-formed edges of the same ranges are accepted, so the
    // rule cannot be "refuse everything" and pass.
    expect(bridge.setSpeed(0)).toBe(true);
    expect(bridge.setSpeed(255)).toBe(true);
    expect(bridge.select(0xffffffff)).toBe(true);
    expect(bridge.useObject(0, 1, 0xffffffff)).toBe(true);
  });

  it('caps the staging queue so rapid clicking cannot grow it without bound', () => {
    // Nothing downstream bounds this queue. The per-sim intent cap is
    // only ever reached by a command that resolved to a live agent;
    // every Select, every SetSpeed and every command naming an index
    // that no longer exists lands here and touches no intent queue at
    // all. Nothing ticks until the end, which is also what a PAUSED game
    // looks like - the case where this queue does not drain at all.
    //
    // The cap is `max_queued_commands` in content/tuning.toml and is not
    // restated here: a literal would leave this green while silently no
    // longer testing the shipped value. What is asserted is the shape -
    // it stops, it stops somewhere sane, and draining makes room again.
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnAgent(1, 1, 80);

    let accepted = 0;
    const attempts = 10000;
    for (let i = 0; i < attempts; i++) {
      if (bridge.select(0)) accepted++;
    }
    expect(accepted).toBeGreaterThan(0);
    expect(accepted).toBeLessThan(attempts);

    // Not a latch on the handle: draining has to make room, or the game
    // would stop accepting input permanently after one burst.
    bridge.tick();
    expect(bridge.select(0)).toBe(true);
  });

  it('exposes the world hash as a bigint that tracks simulation state', () => {
    const bridge = new SimBridge(new SimHandle(16, 16), wasmMemory);
    bridge.spawnObject(12, 1, 'fridge');
    bridge.spawnAgent(1, 1, 20);

    const before = bridge.worldHash();
    // A u64 digest routed through Number() silently loses its low bits,
    // and the low bits are the whole point of a digest comparison.
    expect(typeof before).toBe('bigint');

    for (let i = 0; i < 10; i++) bridge.tick();
    // Causal: the bridge reads live simulation state through the handle
    // rather than returning something captured once at construction.
    expect(bridge.worldHash()).not.toBe(before);
  });
});
