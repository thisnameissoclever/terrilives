import { EventEmitter } from 'node:events';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as guideBuilder from '../../scripts/build-player-guide.mjs';
import { changelogPlugin } from '../changelog/plugin.js';
import { playerGuidePlugin } from '../guide/plugin.js';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const CHANGELOG_NOTES = path.join(ROOT, 'docs/player/changelog');
const CHANGELOG_STYLE = path.join(ROOT, 'web/changelog/style.css');
const GUIDE_DIR = path.join(ROOT, 'web/guide');
const PLAYER_DOCS = path.join(ROOT, 'docs/player');

type Middleware = (
  request: { method?: string; url?: string },
  response: {
    writeHead: (status: number, headers?: Record<string, string>) => void;
    end: (body?: unknown) => void;
  },
  next: (error?: unknown) => void,
) => void;

function attachServer(plugin: { configureServer?: unknown }) {
  const watcher = new EventEmitter() as EventEmitter & { add: ReturnType<typeof vi.fn> };
  watcher.add = vi.fn();
  const ws = { send: vi.fn() };
  let middleware: Middleware | undefined;
  (plugin.configureServer as Function)({
    config: { root: path.join(ROOT, 'web') },
    watcher,
    ws,
    middlewares: {
      use: (fn: Middleware) => { middleware = fn; },
    },
  });
  if (!middleware) throw new Error('Expected plugin middleware to be registered');
  const dispatch = (method: string, url: string) => {
    let status = 0;
    let headers: Record<string, string> | undefined;
    let body: unknown = 'untouched';
    let nextCalled = false;
    let nextError: unknown;
    middleware!(
      { method, url },
      {
        writeHead: (code, value) => { status = code; headers = value; },
        end: (chunk) => { body = chunk; },
      },
      (error) => { nextCalled = true; nextError = error; },
    );
    return { status, headers, body, nextCalled, nextError };
  };
  return { watcher, ws, dispatch };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe('changelogPlugin and playerGuidePlugin', () => {
  it('registers watched files and skips changelog notes in playerGuidePlugin', () => {
    const watched: string[] = [];
    const plugin = playerGuidePlugin();
    (plugin.buildStart as Function).call({ addWatchFile: (id: string) => watched.push(path.resolve(id)) });

    expect(watched.some((entry) => entry === path.join(PLAYER_DOCS, 'navigation.json'))).toBe(true);
    expect(watched.some((entry) => entry === path.join(GUIDE_DIR, 'controls.js'))).toBe(true);
    expect(watched.some((entry) => entry === CHANGELOG_STYLE)).toBe(true);
    expect(watched.some((entry) => entry === CHANGELOG_NOTES || entry.startsWith(CHANGELOG_NOTES + path.sep))).toBe(false);
  });

  it('watches both changelog notes and presentation assets and ignores non-string events', () => {
    const changelog = attachServer(changelogPlugin());
    expect(changelog.watcher.add).toHaveBeenCalledWith([CHANGELOG_NOTES, path.join(ROOT, 'web/changelog')]);

    expect(() => changelog.watcher.emit('all', 'change', undefined)).not.toThrow();
    expect(() => changelog.watcher.emit('all', 'change', null)).not.toThrow();
    expect(changelog.ws.send).not.toHaveBeenCalled();

    changelog.watcher.emit('all', 'change', '../web/changelog/style.css');
    expect(changelog.ws.send).toHaveBeenCalledTimes(1);
    changelog.watcher.emit('all', 'change', path.join(CHANGELOG_NOTES, '2026-10-01-note.md'));
    expect(changelog.ws.send).toHaveBeenCalledTimes(2);
  });

  it('preserves query strings on redirects, omits HEAD bodies, and passes POST to next', () => {
    const changelog = attachServer(changelogPlugin());
    expect(changelog.dispatch('GET', '/changelog?from=app')).toMatchObject({
      status: 302,
      headers: { Location: './changelog/?from=app' },
      nextCalled: false,
    });
    expect(changelog.dispatch('HEAD', '/changelog/')).toMatchObject({
      status: 200,
      headers: { 'Content-Type': 'text/html; charset=utf-8' },
      body: undefined,
      nextCalled: false,
    });
    expect(changelog.dispatch('POST', '/changelog/')).toMatchObject({ status: 0, nextCalled: true });

    const guide = attachServer(playerGuidePlugin());
    expect(guide.dispatch('GET', '/guide?q=sleep')).toMatchObject({
      status: 302,
      headers: { Location: './guide/?q=sleep' },
      nextCalled: false,
    });
    expect(guide.dispatch('HEAD', '/guide/')).toMatchObject({
      status: 200,
      headers: { 'Content-Type': 'text/html; charset=utf-8' },
      body: undefined,
      nextCalled: false,
    });
    expect(guide.dispatch('HEAD', '/guide/missing')).toMatchObject({
      status: 404,
      body: undefined,
      nextCalled: false,
    });
    expect(guide.dispatch('GET', '/guide/missing')).toMatchObject({
      status: 404,
      body: 'This guide page is unavailable.',
      nextCalled: false,
    });
    expect(guide.dispatch('POST', '/guide/')).toMatchObject({ status: 0, nextCalled: true });
  });

  it('serves JPEG MIME types and keeps cache intact on changelog-only watcher events', () => {
    const jpegBytes = new Uint8Array([0xff, 0xd8, 0xff, 0xd9]);
    const spy = vi.spyOn(guideBuilder, 'buildPlayerGuide').mockImplementation(() => new Map<string, string | Uint8Array>([
      ['guide/index.html', '<h1>Guide</h1>'],
      ['guide/photo.jpg', jpegBytes],
      ['guide/photo.JPG', jpegBytes],
      ['guide/photo.jpeg', jpegBytes],
      ['guide/search-index.json', '[]'],
    ]));
    const guide = attachServer(playerGuidePlugin());

    expect(guide.dispatch('GET', '/guide/photo.jpg')).toMatchObject({ status: 200, headers: { 'Content-Type': 'image/jpeg' }, body: jpegBytes });
    expect(guide.dispatch('GET', '/guide/photo.JPG')).toMatchObject({ status: 200, headers: { 'Content-Type': 'image/jpeg' }, body: jpegBytes });
    expect(guide.dispatch('GET', '/guide/photo.jpeg')).toMatchObject({ status: 200, headers: { 'Content-Type': 'image/jpeg' }, body: jpegBytes });
    expect(guide.dispatch('GET', '/guide/search-index.json')).toMatchObject({ status: 200, headers: { 'Content-Type': 'application/json' }, body: '[]' });
    expect(spy).toHaveBeenCalledTimes(1);

    expect(() => guide.watcher.emit('all', 'change', undefined)).not.toThrow();
    guide.watcher.emit('all', 'change', path.join(CHANGELOG_NOTES, '2026-10-01-note.md'));
    expect(guide.ws.send).not.toHaveBeenCalled();
    guide.dispatch('GET', '/guide/');
    expect(spy).toHaveBeenCalledTimes(1);

    guide.watcher.emit('all', 'change', '../web/changelog/style.css');
    expect(guide.ws.send).toHaveBeenCalledWith({ type: 'full-reload', path: '/guide/*' });
    guide.dispatch('GET', '/guide/');
    expect(spy).toHaveBeenCalledTimes(2);
  });
});
