import { CURRENT_SAVE_VERSION } from '../src/storage/save-header.js';
import { describe, expect, it, vi } from 'vitest';

import { SaveRefusedError } from '../src/bridge.js';
import type { SaveStore } from '../src/storage/save-store.js';
import {
  PersistenceController,
  applyPersistenceControlState,
  restorePersistenceFocus,
  type PersistableSim,
} from '../src/ui/persistence-controller.js';

function deferred<T>(): {
  promise: Promise<T>;
  resolve(value: T): void;
  reject(reason: Error): void;
} {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((pass, fail) => {
    resolve = pass;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function status() {
  const attributes = new Map<string, string>();
  return {
    textContent: '',
    attributes,
    setAttribute(name: string, value: string) {
      attributes.set(name, value);
    },
    removeAttribute(name: string) {
      attributes.delete(name);
    },
  };
}

function sim(load = true): PersistableSim & { tick: number } {
  return {
    tick: 0,
    saveBytes: () => new Uint8Array([1, 2, 3]),
    loadBytes: () => load,
    clockTick() {
      return this.tick;
    },
    dayTicks: () => 100,
  };
}

it('marks storage waits immediately and clears the spinner on success and failure', async () => {
  const wait = deferred<Uint8Array | null>(), view = status();
  const backend = store(null); backend.load = () => wait.promise;
  const controller = new PersistenceController(backend, sim(), view);
  const load = controller.load(); expect(view.attributes.get('data-pending')).toBe('true');
  wait.resolve(new Uint8Array([1])); await load; expect(view.attributes.has('data-pending')).toBe(false);
  backend.load = async () => { throw Error('Storage unavailable'); };
  await controller.load(); expect(view.attributes.has('data-pending')).toBe(false);
});

it('reports idle only after the running operation finishes, so a close save is not skipped', async () => {
  const write = deferred<void>();
  const backend = store(null);
  backend.save = () => write.promise;
  const controller = new PersistenceController(backend, sim(), status());
  await controller.whenIdle();
  const saving = controller.save();
  let idle = false;
  const waiting = controller.whenIdle().then(() => { idle = true; });
  expect(await controller.saveAutomatically()).toBe(false);
  await Promise.resolve();
  expect(idle).toBe(false);
  write.resolve();
  await saving;
  await waiting;
  expect(idle).toBe(true);
  backend.save = async () => {};
  expect(await controller.saveAutomatically()).toBe(true);
});

function store(saved: Uint8Array | null, lastGood: Uint8Array | null = null): SaveStore & {
  saves: Uint8Array[];
  cleared: number;
  recoveries: number;
  restored: Array<{ unreadable: Uint8Array; lastGood: Uint8Array }>;
} {
  return {
    saves: [],
    cleared: 0,
    recoveries: 0,
    restored: [],
    async load() {
      return saved;
    },
    async lastGoodCopy() {
      this.recoveries++;
      return lastGood;
    },
    async restoreLastGood(unreadable, copy) {
      this.restored.push({ unreadable, lastGood: copy });
      return true;
    },
    async save(bytes) {
      this.saves.push(bytes);
    },
    async clear() {
      this.cleared++;
    },
    close() {},
  };
}

function focusTarget(disabled = false) {
  return {
    disabled,
    focus: vi.fn(),
  };
}

describe('restorePersistenceFocus', () => {
  it('prefers the enabled opener when focus is on the body or nowhere', () => {
    const body = {} as Node;
    for (const activeElement of [body, null]) {
      const opener = focusTarget();
      const fallback = focusTarget();

      expect(
        restorePersistenceFocus(
          { activeElement, body },
          { open: false, contains: () => false },
          opener,
          [fallback],
        ),
      ).toBe(true);
      expect(opener.focus).toHaveBeenCalledTimes(1);
      expect(fallback.focus).not.toHaveBeenCalled();
    }
  });

  it('uses the first enabled fallback when the original opener is disabled', () => {
    const body = {} as Node;
    const stranded = {} as Node;
    const opener = focusTarget(true);
    const disabledFallback = focusTarget(true);
    const enabledFallback = focusTarget();

    expect(
      restorePersistenceFocus(
        { activeElement: stranded, body },
        { open: false, contains: (node) => node === stranded },
        opener,
        [disabledFallback, enabledFallback],
      ),
    ).toBe(true);
    expect(opener.focus).not.toHaveBeenCalled();
    expect(disabledFallback.focus).not.toHaveBeenCalled();
    expect(enabledFallback.focus).toHaveBeenCalledTimes(1);
  });

  it('does not steal deliberate focus outside the closed dialog', () => {
    const body = {} as Node;
    const deliberate = {} as Node;
    const opener = focusTarget();
    const fallback = focusTarget();

    expect(
      restorePersistenceFocus(
        { activeElement: deliberate, body },
        { open: false, contains: () => false },
        opener,
        [fallback],
      ),
    ).toBe(false);
    expect(opener.focus).not.toHaveBeenCalled();
    expect(fallback.focus).not.toHaveBeenCalled();
  });

  it('does not move focus out of a dialog that is still open', () => {
    const body = {} as Node;
    const activeElement = {} as Node;
    const opener = focusTarget();

    expect(
      restorePersistenceFocus(
        { activeElement, body },
        { open: true, contains: (node) => node === activeElement },
        opener,
        [],
      ),
    ).toBe(false);
    expect(opener.focus).not.toHaveBeenCalled();
  });

  it('leaves focus stranded when no game action is enabled', () => {
    const body = {} as Node;
    const opener = focusTarget(true);
    const fallback = focusTarget(true);

    expect(
      restorePersistenceFocus(
        { activeElement: body, body },
        { open: false, contains: () => false },
        opener,
        [fallback],
      ),
    ).toBe(false);
    expect(opener.focus).not.toHaveBeenCalled();
    expect(fallback.focus).not.toHaveBeenCalled();
  });
});

describe('PersistenceController', () => {
  it.each(['save', 'load'] as const)('retains local %s failure identity, cause and operation context for extensible and frozen Errors', async (operation) => {
    for (const frozen of [false, true]) {
      const original = new TypeError('Local persistence callback failed', { cause: new Error('Invalid game state') });
      const stack = original.stack;
      if (frozen) Object.freeze(original);
      const backend = store(new Uint8Array([9])), game = sim(), report = vi.fn();
      if (operation === 'save') game.saveBytes = () => { throw original; };
      else game.loadBytes = () => { throw original; };
      const controller = new PersistenceController(backend, game, status(), report);
      expect(await controller[operation]()).toBe(false);
      expect(report).toHaveBeenCalledOnce();
      const received = report.mock.calls[0][0] as Error & { persistence: unknown; originalError?: Error };
      expect(received.name).toBe(original.name); expect(received.stack).toBe(stack); expect(received.cause).toBe(original.cause);
      expect(received.persistence).toEqual({ operation });
      if (frozen) expect(received.originalError).toBe(original); else expect(received).toBe(original);
    }
  });

  it('retains a local non-Error failure as bounded data without conversion or an invented original stack', async () => {
    let conversions = 0;
    const game = sim(), report = vi.fn();
    game.saveBytes = () => { throw { problem: 'capture failed', toString() { conversions++; throw new Error('Unsafe conversion'); } }; };
    const controller = new PersistenceController(store(null), game, status(), report);
    expect(await controller.save()).toBe(false); expect(conversions).toBe(0); expect(report).toHaveBeenCalledOnce();
    const received = report.mock.calls[0][0] as Error & { persistence: unknown; thrownValue: unknown };
    expect(received).toBeInstanceOf(Error); expect(received.stack).toBeUndefined(); expect(Object.hasOwn(received, 'cause')).toBe(false);
    expect(received.persistence).toEqual({ operation: 'save' });
    expect(received.thrownValue).toEqual({ problem: 'capture failed', toString: { diagnosticLimit: 'unsupported' } });
  });

  it('identifies an unsupported envelope version without claiming the payload is corrupt', async () => {
    const bytes = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION + 1, 0, 17]);
    const view = status();
    const controller = new PersistenceController(store(bytes), sim(false), view);
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(view.textContent).toContain(`version ${CURRENT_SAVE_VERSION + 1} is not supported`);
    const zero = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 0, 0, 17]);
    const zeroView = status();
    const zeroController = new PersistenceController(store(zero), sim(false), zeroView);
    expect(await zeroController.restoreAtStartup()).toBe('invalid');
    expect(zeroView.textContent).toContain('version 0 is not supported');
    expect(view.textContent).toContain('Saving paused');
  });

  it('keeps a V34 slot and skips fallback recovery at startup', async () => {
    const header = [84, 69, 82, 82, 73, 83, 65, 86];
    const preview = new Uint8Array([...header, 34, 0, 17]);
    const lastGood = new Uint8Array([...header, CURRENT_SAVE_VERSION, 0, 19]);
    const backend = store(preview, lastGood);
    const game = sim();
    const loadBytes = vi.spyOn(game, 'loadBytes');
    const controller = new PersistenceController(backend, game, status());

    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(loadBytes).not.toHaveBeenCalled();
    expect(backend.recoveries).toBe(0);
    expect(await controller.saveAutomatically()).toBe(false);
    expect(backend.saves).toEqual([]);
    expect(await backend.load()).toEqual(preview);
  });

  it('reports malformed current V10 as a load failure, not an unsupported version', async () => {
    const bytes = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0, 17]);
    const view = status();
    const controller = new PersistenceController(store(bytes), sim(false), view);
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(view.textContent).toContain('Load failed.');
    expect(view.textContent).not.toContain('not supported');
    expect(view.textContent).toContain('Saving paused');
  });

  it('keeps saving paused through missing retry data and failed clear until confirmed clear succeeds', async () => {
    const backend = store(new Uint8Array([9]));
    const game = sim(false);
    const controller = new PersistenceController(backend, game, status());
    await controller.restoreAtStartup();
    backend.load = async () => null;
    expect(await controller.load()).toBe(false);
    expect(controller.controlState().saveDisabled).toBe(true);
    backend.clear = async () => { throw new Error('denied'); };
    expect(await controller.clear()).toBe(false);
    expect(controller.controlState().saveDisabled).toBe(true);
    expect(await controller.save()).toBe(false);
    backend.clear = async () => {};
    expect(await controller.clear()).toBe(true);
    expect(controller.controlState().saveDisabled).toBe(false);
    expect(controller.controlState().loadDisabled).toBe(true);
    game.tick = 100;
    controller.updateAutosave();
    await Promise.resolve();
    expect(backend.saves).toHaveLength(1);
  });

  it.each(['invalid', 'unavailable'] as const)(
    'protects the original slot after %s startup restore until Load succeeds',
    async (failure) => {
      const original = new Uint8Array([9]);
      const backend = store(original);
      const game = sim(false);
      const capture = vi.fn(game.saveBytes);
      game.saveBytes = capture;
      if (failure === 'unavailable') {
        backend.load = async () => { throw new Error('storage unavailable'); };
      }
      const view = status();
      const controller = new PersistenceController(backend, game, view);

      expect(await controller.restoreAtStartup()).toBe(failure);
      expect(controller.controlState()).toEqual({
        saveDisabled: true,
        loadDisabled: false,
        newGameDisabled: false,
        exportDisabled: false,
        importDisabled: false,
        confirmationDisabled: false,
      });
      expect(view.textContent).toContain('Saving paused');
      expect(view.textContent).not.toContain('kept');
      expect(view.textContent).toContain('Retry Load or confirm New game');
      game.tick = 100;
      controller.updateAutosave();
      expect(await controller.save()).toBe(false);
      expect(capture).not.toHaveBeenCalled();
      expect(backend.saves).toEqual([]);

      backend.load = async () => original;
      expect(await controller.load()).toBe(false);
      expect(controller.controlState().saveDisabled).toBe(true);
      game.loadBytes = () => true;
      expect(await controller.load()).toBe(true);
      expect(controller.controlState().saveDisabled).toBe(false);
      expect(await controller.save()).toBe(true);
      expect(backend.saves).toHaveLength(1);
    },
  );

  it('distinguishes a new game, a restored game and invalid bytes', async () => {
    const newStatus = status();
    expect(
      await new PersistenceController(store(null), sim(), newStatus).restoreAtStartup(),
    ).toBe('new');
    expect(newStatus.textContent).toBe('No save yet');

    const loadedStatus = status();
    const loaded = new PersistenceController(
      store(new Uint8Array([9])),
      sim(true),
      loadedStatus,
    );
    expect(await loaded.restoreAtStartup()).toBe('loaded');
    expect(loadedStatus.textContent).toBe('Saved game loaded');
    expect(loaded.hasSavedGame()).toBe(true);

    const invalidStatus = status();
    const invalid = new PersistenceController(
      store(new Uint8Array([9])),
      sim(false),
      invalidStatus,
    );
    expect(await invalid.restoreAtStartup()).toBe('invalid');
    expect(invalidStatus.textContent).toContain('Saving paused');
    expect(invalidStatus.attributes.get('data-kind')).toBe('error');
    expect(invalid.hasSavedGame()).toBe(false);
  });

  it('keeps the running game and reports a storage or validation failure', async () => {
    const view = status();
    const report = vi.fn();
    const broken = store(new Uint8Array([9]));
    broken.load = async () => {
      throw new Error('denied');
    };
    const controller = new PersistenceController(broken, sim(), view, report);

    expect(await controller.load()).toBe(false);
    expect(view.textContent).toContain('Load failed. Saving paused. Retry Load or confirm New game to resume saving.');
    expect(report).toHaveBeenCalledTimes(1);
  });

  it('reports a save the simulation refuses and stores nothing (issue 312, [AP-save-queue])', async () => {
    const view = status();
    const report = vi.fn();
    const backend = store(null);
    const game = sim();
    const refusal = new SaveRefusedError();
    game.saveBytes = () => { throw refusal; };
    const controller = new PersistenceController(backend, game, view, report);

    expect(await controller.save()).toBe(false);
    expect(backend.saves).toEqual([]);
    expect(view.textContent).toBe('Save failed. Try again.');
    expect(view.attributes.get('data-kind')).toBe('error');
    expect(report).toHaveBeenCalledWith(refusal);
    expect(await controller.exportSave(() => { throw new Error('nothing to deliver'); })).toBe(false);
    expect(report).toHaveBeenCalledTimes(2);
  });

  it('autosaves once when each new day is first observed', async () => {
    const game = sim();
    const backend = store(null);
    const controller = new PersistenceController(backend, game, status());
    await controller.restoreAtStartup();

    game.tick = 99;
    controller.updateAutosave();
    game.tick = 100;
    controller.updateAutosave();
    controller.updateAutosave();
    await Promise.resolve();
    await Promise.resolve();
    expect(backend.saves).toHaveLength(1);
    expect(controller.hasSavedGame()).toBe(true);

    game.tick = 200;
    controller.updateAutosave();
    await Promise.resolve();
    await Promise.resolve();
    expect(backend.saves).toHaveLength(2);
  });

  it('does not reload after a save slot fails to clear', async () => {
    const backend = store(null);
    backend.clear = async () => {
      throw new Error('locked');
    };
    const view = status();
    const controller = new PersistenceController(backend, sim(), view);

    expect(await controller.clear()).toBe(false);
    expect(view.textContent).toBe('Could not remove the saved game. Try New game again.');
  });

  it('marks a successfully cleared slot unavailable to Load', async () => {
    const backend = store(new Uint8Array([9]));
    const controller = new PersistenceController(backend, sim(), status());
    await controller.restoreAtStartup();
    expect(controller.hasSavedGame()).toBe(true);

    expect(await controller.clear()).toBe(true);
    expect(controller.hasSavedGame()).toBe(false);
  });

  it('does not let an autosave capture the world while Load is pending', async () => {
    const read = deferred<Uint8Array | null>();
    const game = sim();
    const saveBytes = vi.fn(() => new Uint8Array([1, 2, 3]));
    const loadBytes = vi.fn(() => {
      game.tick = 0;
      return true;
    });
    game.saveBytes = saveBytes;
    game.loadBytes = loadBytes;
    const calls: string[] = [];
    const backend: SaveStore = {
      async load() {
        calls.push('load started');
        const bytes = await read.promise;
        calls.push('load finished');
        return bytes;
      },
      async lastGoodCopy() { return null; },
      async restoreLastGood() { return false; },
      async save() {
        calls.push('save');
      },
      async clear() {
        calls.push('clear');
      },
      close() {},
    };
    const controller = new PersistenceController(backend, game, status());

    game.tick = 100;
    const loading = controller.load();
    expect(controller.controlState()).toEqual({
      saveDisabled: true,
      loadDisabled: true,
      newGameDisabled: true,
      exportDisabled: true,
      importDisabled: true,
      confirmationDisabled: true,
    });

    controller.updateAutosave();
    expect(saveBytes).not.toHaveBeenCalled();
    expect(calls).toEqual(['load started']);

    read.resolve(new Uint8Array([9]));
    expect(await loading).toBe(true);
    expect(loadBytes).toHaveBeenCalledTimes(1);
    expect(calls).toEqual(['load started', 'load finished']);
    expect(controller.controlState()).toEqual({
      saveDisabled: false,
      loadDisabled: false,
      newGameDisabled: false,
      exportDisabled: false,
      importDisabled: false,
      confirmationDisabled: false,
    });
  });

  it('does not let Save resurrect a slot while New Game clear is pending', async () => {
    const clearing = deferred<void>();
    const game = sim();
    const saveBytes = vi.fn(() => new Uint8Array([1, 2, 3]));
    game.saveBytes = saveBytes;
    const calls: string[] = [];
    const backend: SaveStore = {
      async load() {
        calls.push('load');
        return new Uint8Array([9]);
      },
      async lastGoodCopy() { return null; },
      async restoreLastGood() { return false; },
      async save() {
        calls.push('save');
      },
      async clear() {
        calls.push('clear started');
        await clearing.promise;
        calls.push('clear finished');
      },
      close() {},
    };
    const view = status();
    const controller = new PersistenceController(backend, game, view);
    expect(await controller.restoreAtStartup()).toBe('loaded');

    const clearResult = controller.clear();
    expect(view.textContent).toBe('Starting new game');
    expect(controller.controlState()).toEqual({
      saveDisabled: true,
      loadDisabled: true,
      newGameDisabled: true,
      exportDisabled: true,
      importDisabled: true,
      confirmationDisabled: true,
    });

    expect(await controller.save()).toBe(false);
    expect(saveBytes).not.toHaveBeenCalled();
    expect(calls).toEqual(['load', 'clear started']);

    clearing.resolve();
    expect(await clearResult).toBe(true);
    expect(calls).toEqual(['load', 'clear started', 'clear finished']);
    expect(controller.hasSavedGame()).toBe(false);
    expect(controller.controlState()).toEqual({
      saveDisabled: false,
      loadDisabled: true,
      newGameDisabled: false,
      exportDisabled: false,
      importDisabled: false,
      confirmationDisabled: false,
    });
  });

  it('disables already-open dialog confirmations with the top-level controls', () => {
    const targets = {
      save: { disabled: false },
      load: { disabled: false },
      newGame: { disabled: false },
      exportSave: { disabled: false },
      importSave: { disabled: false },
      confirmLoad: { disabled: false },
      confirmNewGame: { disabled: false },
      confirmImport: { disabled: false },
    };

    applyPersistenceControlState(
      {
        saveDisabled: true,
        loadDisabled: true,
        newGameDisabled: true,
        exportDisabled: true,
        importDisabled: true,
        confirmationDisabled: true,
      },
      targets,
    );

    expect(targets).toEqual({
      save: { disabled: true },
      load: { disabled: true },
      newGame: { disabled: true },
      exportSave: { disabled: true },
      importSave: { disabled: true },
      confirmLoad: { disabled: true },
      confirmNewGame: { disabled: true },
      confirmImport: { disabled: true },
    });

    applyPersistenceControlState(
      {
        saveDisabled: false,
        loadDisabled: true,
        newGameDisabled: false,
        exportDisabled: false,
        importDisabled: true,
        confirmationDisabled: false,
      },
      targets,
    );

    expect(targets).toEqual({
      save: { disabled: false },
      load: { disabled: true },
      newGame: { disabled: false },
      exportSave: { disabled: false },
      importSave: { disabled: true },
      confirmLoad: { disabled: true },
      confirmNewGame: { disabled: false },
      confirmImport: { disabled: true },
    });
  });
});

describe('PersistenceController after an interrupted save', () => {
  const empty = new Uint8Array();
  const lastGood = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0, 5, 5]);
  const damaged = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0, 5]);

  /** A sim that rejects the damaged bytes and accepts the last good copy. */
  function pickySim(accepts: Uint8Array): PersistableSim & { tick: number; loads: Uint8Array[] } {
    const game = sim(true) as PersistableSim & { tick: number; loads: Uint8Array[] };
    game.loads = [];
    game.loadBytes = (bytes) => {
      game.loads.push(bytes);
      return bytes.length === accepts.length && bytes.every((value, index) => value === accepts[index]);
    };
    return game;
  }

  it('loads the last good copy when the slot is cut off, and keeps saving', async () => {
    const backend = store(damaged, lastGood);
    const view = status();
    const controller = new PersistenceController(backend, pickySim(lastGood), view);

    expect(await controller.restoreAtStartup()).toBe('loaded');
    expect(backend.recoveries).toBe(1);
    expect(backend.restored).toEqual([{ unreadable: damaged, lastGood }]);
    expect(view.textContent).toContain('last good copy');
    expect(view.attributes.get('data-kind')).toBeUndefined();
    expect(controller.isSavingPaused()).toBe(false);
    expect(controller.hasSavedGame()).toBe(true);
    expect(await controller.save()).toBe(true);
  });

  it('loads the last good copy when an empty slot has one', async () => {
    const backend = store(empty, lastGood);
    const controller = new PersistenceController(backend, pickySim(lastGood), status());
    expect(await controller.restoreAtStartup()).toBe('loaded');
    expect(controller.isSavingPaused()).toBe(false);
  });

  it('never lets a refused admin save reach storage or start a recovery (issue 312, [AP-save-queue])', async () => {
    // The simulation refuses to save while an admin command is queued or a
    // broken admin session left edits that would not load. The bridge turns
    // that refusal into SaveRefusedError, so no empty bytes are ever written
    // and nothing here looks like an interrupted write.
    const backend = store(lastGood, damaged);
    const game = pickySim(lastGood);
    let refusing = false;
    game.saveBytes = () => {
      if (refusing) throw new SaveRefusedError();
      return lastGood;
    };
    const view = status();
    const controller = new PersistenceController(backend, game, view, () => undefined);
    expect(await controller.restoreAtStartup()).toBe('loaded');
    expect(backend.recoveries).toBe(0);

    refusing = true;
    expect(await controller.save()).toBe(false);
    game.tick = 250;
    controller.updateAutosave();
    await vi.waitFor(() => expect(view.textContent).toBe('Save failed. Try again.'));
    expect(backend.saves).toEqual([]);
    expect(backend.recoveries).toBe(0);
    expect(backend.restored).toEqual([]);
    expect(controller.isSavingPaused()).toBe(false);

    // The slot and its last good copy are what they were, so Load reads the
    // slot itself and never falls back to the copy.
    expect(await controller.load()).toBe(true);
    expect(view.textContent).toBe('Saved game loaded');
    expect(backend.recoveries).toBe(0);
    expect(backend.restored).toEqual([]);

    refusing = false;
    expect(await controller.save()).toBe(true);
    expect(backend.saves).toEqual([lastGood]);
  });

  it('treats an empty slot with no last good copy as no save instead of a failed load', async () => {
    const view = status();
    const backend = store(empty);
    const controller = new PersistenceController(backend, sim(false), view);

    expect(await controller.restoreAtStartup()).toBe('new');
    expect(view.textContent).toBe('No save yet');
    expect(view.attributes.get('data-kind')).toBeUndefined();
    expect(controller.isSavingPaused()).toBe(false);
    expect(controller.hasSavedGame()).toBe(false);
  });

  it('still protects a cut-off slot when there is no usable last good copy', async () => {
    const view = status();
    const backend = store(damaged);
    const controller = new PersistenceController(backend, sim(false), view);

    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(view.textContent).toContain('Load failed.');
    expect(controller.isSavingPaused()).toBe(true);
  });

  it('still protects the slot when the last good copy cannot be loaded either', async () => {
    const backend = store(damaged, lastGood);
    const controller = new PersistenceController(backend, sim(false), status());
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(controller.isSavingPaused()).toBe(true);
  });

  it('never replaces a slot from a version this build does not support', async () => {
    const newer = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION + 1, 0, 17]);
    const backend = store(newer, lastGood);
    const controller = new PersistenceController(backend, pickySim(lastGood), status());
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(backend.recoveries).toBe(0);
  });

  it('does the same on an explicit Load', async () => {
    const backend = store(damaged, lastGood);
    const view = status();
    const controller = new PersistenceController(backend, pickySim(lastGood), view);
    expect(await controller.load()).toBe(true);
    expect(view.textContent).toContain('last good copy');
    expect(controller.isSavingPaused()).toBe(false);

    const none = new PersistenceController(store(empty), sim(false), status());
    expect(await none.load()).toBe(false);
    expect(none.isSavingPaused()).toBe(false);
  });

  it('reports storage failure while recovering as unavailable and keeps saving paused', async () => {
    const backend = store(damaged, lastGood);
    backend.lastGoodCopy = async () => { throw new Error('denied'); };
    const controller = new PersistenceController(backend, sim(false), status(), () => {});
    expect(await controller.restoreAtStartup()).toBe('unavailable');
    expect(controller.isSavingPaused()).toBe(true);
  });
  it('does not replace the slot with a copy this build cannot load', async () => {
    const backend = store(damaged, lastGood);
    const controller = new PersistenceController(backend, sim(false), status());
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(backend.restored).toEqual([]);
  });

  it('keeps saving paused when the slot changed before it could be replaced', async () => {
    const backend = store(damaged, lastGood);
    backend.restoreLastGood = async () => false;
    const view = status();
    const controller = new PersistenceController(backend, pickySim(lastGood), view);
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(controller.isSavingPaused()).toBe(true);
    expect(view.textContent).toContain('Saving paused');
  });

  it('keeps saving paused when another tab saved while an empty slot was being restored', async () => {
    const backend = store(empty, lastGood);
    backend.restoreLastGood = async () => false;
    const controller = new PersistenceController(backend, pickySim(lastGood), status());
    const view = status();
    const retry = new PersistenceController(backend, pickySim(lastGood), view);
    expect(await retry.restoreAtStartup()).toBe('invalid');
    expect(view.attributes.get('data-kind')).toBe('error');
    expect(view.textContent).toContain('Saving paused');
    expect(await controller.restoreAtStartup()).toBe('invalid');
    expect(controller.isSavingPaused()).toBe(true);
    expect(controller.hasSavedGame()).toBe(false);

    // Another tab has since saved: Export reads that save, not the empty slot.
    const written = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0, 7]);
    backend.load = async () => written;
    const delivered = vi.fn();
    expect(await controller.exportSave(delivered)).toBe(true);
    expect(delivered).toHaveBeenCalledWith(written);
  });

  it('lets Import replace an empty slot while saving is paused, and has nothing to Export', async () => {
    const backend = store(empty);
    backend.load = async () => { throw new Error('storage unavailable'); };
    const controller = new PersistenceController(backend, sim(true), status(), () => {});
    expect(await controller.restoreAtStartup()).toBe('unavailable');
    backend.load = async () => empty;

    const delivered = vi.fn();
    expect(await controller.exportSave(delivered)).toBe(false);
    expect(delivered).not.toHaveBeenCalled();

    const imported = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0, 1]);
    expect(controller.acceptImportFile(imported)).toBe(true);
    expect(await controller.importSave(imported)).toBe(true);
    expect(controller.isSavingPaused()).toBe(false);
  });
});
