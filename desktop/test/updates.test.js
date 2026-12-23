'use strict';

const assert = require('node:assert/strict');
const { EventEmitter } = require('node:events');
const { test } = require('node:test');

const { startUpdateCheck } = require('../src/updates.js');

/** A stand-in for electron-updater's autoUpdater that records every call. */
function fakeUpdater({ fails = false } = {}) {
  const updater = new EventEmitter();
  updater.calls = [];
  updater.checkForUpdates = async () => {
    updater.calls.push('checkForUpdates');
    if (fails) throw new Error('offline');
    return null;
  };
  updater.quitAndInstall = () => updater.calls.push('quitAndInstall');
  updater.downloadUpdate = async () => updater.calls.push('downloadUpdate');
  return updater;
}

test('a failed background download is not left unhandled', async () => {
  const updater = fakeUpdater();
  let handled = false;
  const failed = Promise.reject(new Error('download dropped'));
  const original = failed.catch.bind(failed);
  failed.catch = (handler) => { handled = true; return original(handler); };
  updater.checkForUpdates = async () => ({ downloadPromise: failed });
  await startUpdateCheck({ platform: 'win32', autoUpdater: updater, nativeUpdater: new EventEmitter(), notify: () => {} });
  assert.equal(handled, true);
});

for (const platform of ['win32', 'darwin']) {
  test(`${platform} checks at launch, downloads quietly and installs on quit`, async () => {
    const updater = fakeUpdater();
    const native = new EventEmitter();
    const news = [];
    assert.equal(await startUpdateCheck({ platform, autoUpdater: updater, nativeUpdater: native, notify: (n) => news.push(n) }), true);
    assert.equal(updater.autoDownload, true);
    assert.equal(updater.autoInstallOnAppQuit, true);
    assert.deepEqual(updater.calls, ['checkForUpdates']);
    // Nothing is shown while checking or downloading.
    updater.emit('checking-for-update');
    updater.emit('update-available', { version: '1.2.0' });
    updater.emit('download-progress', { percent: 50 });
    updater.emit('update-not-available', { version: '1.1.0' });
    assert.deepEqual(news, []);
    updater.emit('update-downloaded', { version: '1.2.0' });
    if (platform === 'darwin') {
      // Squirrel.Mac has not staged it yet, so nothing is promised.
      assert.deepEqual(news, []);
      native.emit('update-downloaded', {}, '', 'Natural Causes 1.2.0');
    }
    assert.deepEqual(news, [{ kind: 'ready', version: '1.2.0' }]);
    // It never restarts the game or downloads by hand.
    assert.deepEqual(updater.calls, ['checkForUpdates']);
  });

  test(`a failed ${platform} check is logged and shows nothing`, async () => {
    const updater = fakeUpdater({ fails: true });
    const news = [];
    const logged = [];
    const native = new EventEmitter();
    await startUpdateCheck({ platform, autoUpdater: updater, nativeUpdater: native, notify: (n) => news.push(n), log: (e) => logged.push(e.message) });
    updater.emit('error', new Error('no update file'));
    assert.deepEqual(news, []);
    assert.deepEqual(logged, ['offline', 'no update file']);
  });
}

test('a Mac shows nothing when Squirrel.Mac cannot stage the update', async () => {
  const updater = fakeUpdater();
  const native = new EventEmitter();
  const news = [];
  const logged = [];
  await startUpdateCheck({ platform: 'darwin', autoUpdater: updater, nativeUpdater: native, notify: (n) => news.push(n), log: (e) => logged.push(e.message) });
  updater.emit('update-downloaded', { version: '1.2.0' });
  native.emit('error', new Error('Cannot update while running on a read-only volume'));
  assert.deepEqual(news, []);
  assert.deepEqual(logged, ['Cannot update while running on a read-only volume']);
});

test('a Mac without the native updater checks nothing', async () => {
  const logged = [];
  const updater = fakeUpdater();
  assert.equal(await startUpdateCheck({ platform: 'darwin', autoUpdater: updater, notify: () => assert.fail('notified'), log: (e) => logged.push(e.message) }), false);
  assert.deepEqual(updater.calls, []);
  assert.equal(logged.length, 1);
});

test('other systems check nothing', async () => {
  const untouchable = new Proxy({}, { get(_target, name) { throw new Error(`touched the updater: ${String(name)}`); } });
  assert.equal(await startUpdateCheck({ platform: 'linux', autoUpdater: untouchable, notify: () => assert.fail('notified') }), false);
});

for (const platform of ['win32', 'darwin']) {
  test(`${platform} ignores missing or blank update versions and trims surrounding spaces`, async () => {
    const updater = fakeUpdater();
    const native = new EventEmitter();
    const news = [];
    const logged = [];
    await startUpdateCheck({ platform, autoUpdater: updater, nativeUpdater: native, notify: (n) => news.push(n), log: (e) => logged.push(e.message) });
    for (const info of [null, {}, { version: 123 }, { version: '   ' }]) {
      updater.emit('update-downloaded', info);
      if (platform === 'darwin') native.emit('update-downloaded', {}, '', '');
    }
    assert.deepEqual(news, []);
    assert.equal(logged.length, 4);
    updater.emit('update-downloaded', { version: ' 1.2.0 ' });
    if (platform === 'darwin') {
      native.emit('update-downloaded', {}, '', 'Natural Causes 1.2.0');
      // A duplicate native event must not re-emit the previous version.
      native.emit('update-downloaded', {}, '', 'Natural Causes 1.2.0');
      // Invalid metadata after a valid download must clear the pending version.
      updater.emit('update-downloaded', { version: '1.3.0' });
      updater.emit('update-downloaded', { version: '   ' });
      native.emit('update-downloaded', {}, '', '');
      assert.equal(logged.length, 5);
    }
    assert.deepEqual(news, [{ kind: 'ready', version: '1.2.0' }]);
  });
}
