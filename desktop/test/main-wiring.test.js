'use strict';

const assert = require('node:assert/strict');
const { EventEmitter } = require('node:events');
const fs = require('node:fs');
const Module = require('node:module');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');

const MAIN_PATH = path.join(__dirname, '..', 'src', 'main.js');
const SAVE_FILES_PATH = path.join(__dirname, '..', 'src', 'save-files.js');
const MAIN = fs.readFileSync(MAIN_PATH, 'utf8');
const PRELOAD = fs.readFileSync(path.join(__dirname, '..', 'src', 'preload.js'), 'utf8');

function bootMain(t, { idleGate = null } = {}) {
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'nc-main-wiring-'));
  const resourcesPath = path.join(tempRoot, 'resources');
  const userDataDir = path.join(tempRoot, 'user-data');
  const downloadsDir = path.join(tempRoot, 'downloads');
  fs.mkdirSync(path.join(resourcesPath, 'web'), { recursive: true });
  fs.writeFileSync(path.join(resourcesPath, 'web', 'index.html'), '<!doctype html>');
  fs.mkdirSync(downloadsDir, { recursive: true });

  const windows = [];
  const handlers = new Map();
  let quitCalls = 0;
  let lastSaveDialogOptions = null;

  const app = new EventEmitter();
  app.isPackaged = true;
  app.commandLine = {
    getSwitchValue: (name) => (name === 'user-data-dir' ? userDataDir : ''),
    hasSwitch: (name) => name === 'no-update-check',
  };
  app.setPath = () => {};
  app.getPath = (name) => (name === 'downloads' ? downloadsDir : userDataDir);
  app.requestSingleInstanceLock = () => true;
  app.whenReady = () => Promise.resolve();
  app.quit = () => {
    quitCalls += 1;
    let prevented = false;
    app.emit('will-quit', { preventDefault: () => { prevented = true; } });
    return !prevented;
  };

  const ipcMain = new EventEmitter();
  ipcMain.handle = (channel, fn) => { handlers.set(channel, fn); };

  const defaultSession = new EventEmitter();
  defaultSession.setPermissionRequestHandler = () => {};

  class FakeBrowserWindow extends EventEmitter {
    constructor() {
      super();
      this._destroyed = false;
      this.webContents = new EventEmitter();
      this.webContents.sent = [];
      this.webContents.isDestroyed = () => this._destroyed;
      this.webContents.isCrashed = () => false;
      this.webContents.setAudioMuted = () => {};
      this.webContents.send = (channel, payload) => {
        this.webContents.sent.push({ channel, payload });
      };
      this.webContents.mainFrame = { url: 'natural-causes://game/index.html' };
      windows.push(this);
    }
    isDestroyed() { return this._destroyed; }
    isMinimized() { return false; }
    show() {}
    restore() {}
    focus() {}
    loadURL() { return Promise.resolve(); }
    destroy() {
      if (this._destroyed) return;
      this._destroyed = true;
      this.emit('closed');
    }
  }

  const electronStub = {
    app,
    BrowserWindow: FakeBrowserWindow,
    Menu: { setApplicationMenu: () => {}, buildFromTemplate: (items) => items },
    dialog: { showErrorBox: (title, message) => { throw new Error(`${title}: ${message}`); }, showSaveDialog: async () => ({ canceled: true }) },
    ipcMain,
    protocol: { registerSchemesAsPrivileged: () => {}, handle: () => {} },
    session: { defaultSession },
    shell: { openExternal: async () => {} },
  };

  const realSetTimeout = globalThis.setTimeout;
  const realClearTimeout = globalThis.clearTimeout;
  const scheduled = [];
  const cleared = new Set();
  globalThis.setTimeout = (fn, ms, ...args) => {
    const handle = realSetTimeout(fn, ms, ...args);
    scheduled.push({ handle, ms });
    return handle;
  };
  globalThis.clearTimeout = (handle) => {
    cleared.add(handle);
    return realClearTimeout(handle);
  };

  const realLoad = Module._load;
  const originalResources = Object.getOwnPropertyDescriptor(process, 'resourcesPath');
  const realSaveFiles = require(SAVE_FILES_PATH);
  Object.defineProperty(process, 'resourcesPath', { value: resourcesPath, configurable: true });
  delete require.cache[MAIN_PATH];
  Module._load = function stubLoad(request, parent, isMain) {
    if (request === 'electron') return electronStub;
    if (idleGate && parent && parent.filename === MAIN_PATH && request === './save-files.js') {
      class ControlledSaveFiles extends realSaveFiles.SaveFiles {
        idle() { return idleGate(); }
      }
      return { ...realSaveFiles, SaveFiles: ControlledSaveFiles };
    }
    return realLoad.apply(this, arguments);
  };

  t.after(() => {
    for (const entry of scheduled) realClearTimeout(entry.handle);
    globalThis.setTimeout = realSetTimeout;
    globalThis.clearTimeout = realClearTimeout;
    Module._load = realLoad;
    delete require.cache[MAIN_PATH];
    if (originalResources) Object.defineProperty(process, 'resourcesPath', originalResources);
    else delete process.resourcesPath;
    fs.rmSync(tempRoot, { recursive: true, force: true });
  });

  require(MAIN_PATH);
  return {
    app,
    ipcMain,
    defaultSession,
    downloadsDir,
    windows,
    handlers,
    scheduled,
    cleared,
    getQuitCalls: () => quitCalls,
    getLastSaveDialogOptions: () => lastSaveDialogOptions,
    triggerDownload: (rawFilename) => {
      lastSaveDialogOptions = null;
      defaultSession.emit('will-download', {}, {
        getFilename: () => rawFilename,
        setSaveDialogOptions: (options) => { lastSaveDialogOptions = options; },
      });
      return lastSaveDialogOptions;
    },
    waitReady: async () => {
      for (let i = 0; i < 50 && windows.length === 0; i += 1) {
        await new Promise((resolve) => realSetTimeout(resolve, 10));
      }
      assert.equal(windows.length, 1, 'game window is created during startup');
      return windows[0];
    },
  };
}

test('the export channel checks the sender before it reaches the dialog', () => {
  const start = MAIN.indexOf("ipcMain.handle('natural-causes:export'");
  assert.notEqual(start, -1, 'the export channel is registered');
  const handler = MAIN.slice(start, MAIN.indexOf('});', start));
  const trusted = handler.indexOf('trustedSaveRequest(event);');
  const exported = handler.indexOf('exportSaveFile(name, bytes)');
  assert.notEqual(trusted, -1);
  assert.notEqual(exported, -1);
  assert.ok(trusted < exported, 'trustedSaveRequest runs first');
});

test('the preload exposes the export channel the page calls', () => {
  assert.match(PRELOAD, /exportFile: \(name, bytes\) => ipcRenderer\.invoke\('natural-causes:export', name, bytes\)/);
});

test('the export file writer limits saves to MAX_SAVE_BYTES', () => {
  const start = MAIN.indexOf('createExportFile({');
  assert.notEqual(start, -1, 'createExportFile is called');
  const call = MAIN.slice(start, MAIN.indexOf('});', start));
  assert.match(call, /maxBytes:\s*MAX_SAVE_BYTES\b/);
});

test('duplicate will-quit events during save drain share one timer and clear it promptly', async (t) => {
  let releaseIdle;
  const idlePromise = new Promise((resolve) => { releaseIdle = resolve; });
  const env = bootMain(t, { idleGate: () => idlePromise });
  await env.waitReady();

  let preventedFirst = false;
  let preventedSecond = false;
  env.app.emit('will-quit', { preventDefault: () => { preventedFirst = true; } });
  env.app.emit('will-quit', { preventDefault: () => { preventedSecond = true; } });

  assert.equal(preventedFirst, true);
  assert.equal(preventedSecond, true);
  const quitTimers = env.scheduled.filter((entry) => entry.ms === 5_000);
  assert.equal(quitTimers.length, 1, 'only one quit-drain timer runs for duplicate will-quit events');

  releaseIdle();
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));

  assert.equal(env.cleared.has(quitTimers[0].handle), true, 'quit-drain timer is cleared once idle resolves');
  assert.equal(env.getQuitCalls(), 1, 'app.quit runs once after the drain finishes');

  let preventedAfterDrain = false;
  env.app.emit('will-quit', { preventDefault: () => { preventedAfterDrain = true; } });
  assert.equal(preventedAfterDrain, false, 'follow-up will-quit proceeds after drain completes');
});

test('quitting reports an unexpected save drain failure', async (t) => {
  const failure = new Error('idle failure');
  const warn = t.mock.method(console, 'warn', () => {});
  const unhandled = [];
  const onUnhandled = (reason) => { unhandled.push(reason); };
  process.on('unhandledRejection', onUnhandled);
  t.after(() => process.removeListener('unhandledRejection', onUnhandled));

  const env = bootMain(t, { idleGate: () => Promise.reject(failure) });
  await env.waitReady();

  env.app.emit('will-quit', { preventDefault: () => {} });
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));

  assert.deepEqual(unhandled, []);
  assert.deepEqual(warn.mock.calls.map(({ arguments: args }) => args), [
    ['Could not confirm save writes finished before quitting.', failure],
  ]);
  assert.equal(env.getQuitCalls(), 1);
});

test('installCloseSave removes its IPC listener and clears pending timer on reply', async (t) => {
  const answered = bootMain(t);
  const firstWindow = await answered.waitReady();
  assert.equal(answered.ipcMain.listenerCount('natural-causes:save-finished'), 1);

  let prevented = false;
  firstWindow.emit('close', { preventDefault: () => { prevented = true; } });
  assert.equal(prevented, true);
  const firstCloseTimers = answered.scheduled.filter((entry) => entry.ms === 10_000);
  assert.equal(firstCloseTimers.length, 1);
  const request = firstWindow.webContents.sent.find((entry) => entry.channel === 'natural-causes:save-requested');
  assert.ok(request);

  answered.ipcMain.emit('natural-causes:save-finished', { sender: firstWindow.webContents }, request.payload);
  assert.equal(firstWindow.isDestroyed(), true);
  assert.equal(answered.cleared.has(firstCloseTimers[0].handle), true);
  assert.equal(answered.ipcMain.listenerCount('natural-causes:save-finished'), 0);
});

test('installCloseSave removes its IPC listener and clears pending timer on external destroy', async (t) => {
  const destroyed = bootMain(t);
  const secondWindow = await destroyed.waitReady();
  secondWindow.emit('close', { preventDefault: () => {} });
  const secondCloseTimers = destroyed.scheduled.filter((entry) => entry.ms === 10_000);
  assert.equal(secondCloseTimers.length, 1);

  secondWindow.destroy();
  assert.equal(destroyed.cleared.has(secondCloseTimers[0].handle), true);
  assert.equal(destroyed.ipcMain.listenerCount('natural-causes:save-finished'), 0);
});

test('will-download keeps defaultPath inside downloads and preserves dialog titles', async (t) => {
  const env = bootMain(t);
  await env.waitReady();

  const cases = [
    ['../../outside/report.json', 'Download report', path.join(env.downloadsDir, 'report.json')],
    ['..\\..\\outside\\save.ncsave', 'Export save', path.join(env.downloadsDir, 'save.ncsave')],
    ['C:report.json', 'Export save', path.join(env.downloadsDir, 'download')],
    ['report.json:stream', 'Export save', path.join(env.downloadsDir, 'download')],
    ['CON.json', 'Export save', path.join(env.downloadsDir, 'download')],
    ['CON .json', 'Export save', path.join(env.downloadsDir, 'download')],
    ['NUL   .tar.gz', 'Export save', path.join(env.downloadsDir, 'download')],
    ['CON report.json', 'Download report', path.join(env.downloadsDir, 'CON report.json')],
    ['nul.ncsave', 'Export save', path.join(env.downloadsDir, 'download')],
    ['bad<name>.json', 'Export save', path.join(env.downloadsDir, 'download')],
    ['report.json.', 'Download report', path.join(env.downloadsDir, 'report.json')],
    ['   ', 'Export save', path.join(env.downloadsDir, 'download')],
    ['..', 'Export save', path.join(env.downloadsDir, 'download')],
    ['', 'Export save', path.join(env.downloadsDir, 'download')],
  ];
  for (const [input, expectedTitle, expectedPath] of cases) {
    const options = env.triggerDownload(input);
    assert.equal(options.title, expectedTitle, input);
    assert.equal(options.defaultPath, expectedPath, input);
  }
});
