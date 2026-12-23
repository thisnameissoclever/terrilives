import { existsSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Plugin } from 'vite';
import { buildPlayerGuide, renderQuickHelp } from '../../scripts/build-player-guide.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const source = path.join(root, 'docs/player');
const changelogNotes = path.join(source, 'changelog');
const guidePresentation = path.join(root, 'web/guide');
const sharedPresentation = path.join(root, 'web/changelog');

function isInside(target: string, folder: string): boolean {
  return target === folder || target.startsWith(folder + path.sep);
}

function isGuideInput(resolvedPath: string): boolean {
  if (isInside(resolvedPath, changelogNotes)) return false;
  return isInside(resolvedPath, source)
    || isInside(resolvedPath, guidePresentation)
    || isInside(resolvedPath, sharedPresentation);
}

function addWatchedFiles(addWatchFile: (id: string) => void, folder: string): void {
  if (!existsSync(folder) || isInside(folder, changelogNotes)) return;
  addWatchFile(folder);
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const full = path.join(folder, entry.name);
    if (isInside(full, changelogNotes)) continue;
    if (entry.isDirectory()) addWatchedFiles(addWatchFile, full);
    else if (entry.isFile()) addWatchFile(full);
  }
}

/** Publish and preview the same generated guide and short in-game Help. */
export function playerGuidePlugin(): Plugin {
  let cached: Map<string, string | Uint8Array> | undefined;
  return {
    name: 'natural-causes-player-guide',
    buildStart() {
      for (const folder of [source, guidePresentation, sharedPresentation]) {
        addWatchedFiles((id) => this.addWatchFile(id), folder);
      }
    },
    transformIndexHtml(html) { return html.replace('<!-- PLAYER_HELP -->', renderQuickHelp(root)); },
    generateBundle() {
      for (const [fileName, content] of buildPlayerGuide(root)) this.emitFile({ type: 'asset', fileName, source: content });
    },
    configureServer(server) {
      server.watcher.add([source, guidePresentation, sharedPresentation]);
      server.watcher.on('all', (_event, filename) => {
        if (typeof filename !== 'string' || !filename) return;
        const changed = path.resolve(server.config?.root ?? root, filename);
        if (isGuideInput(changed)) {
          cached = undefined;
          server.ws.send({ type: 'full-reload', path: changed === path.join(source, 'quick-help.md') ? '/' : '/guide/*' });
        }
      });
      server.middlewares.use((request, response, next) => {
        if (request.method !== 'GET' && request.method !== 'HEAD') { next(); return; }
        const url = new URL(request.url ?? '/', 'http://localhost');
        const pathname = url.pathname;
        if (pathname === '/guide') { response.writeHead(302, { Location: `./guide/${url.search}` }); response.end(); return; }
        if (!pathname.startsWith('/guide/')) { next(); return; }
        try {
          cached ??= buildPlayerGuide(root);
          const key = pathname.slice(1) + (pathname.endsWith('/') ? 'index.html' : '');
          const content = cached.get(key);
          if (content === undefined) {
            response.writeHead(404);
            response.end(request.method === 'HEAD' ? undefined : 'This guide page is unavailable.');
            return;
          }
          const lower = key.toLowerCase();
          const type = lower.endsWith('.html') ? 'text/html; charset=utf-8'
            : lower.endsWith('.json') ? 'application/json'
              : lower.endsWith('.png') ? 'image/png'
                : lower.endsWith('.jpg') || lower.endsWith('.jpeg') ? 'image/jpeg'
                  : lower.endsWith('.webp') ? 'image/webp'
                    : 'application/octet-stream';
          response.writeHead(200, { 'Content-Type': type });
          response.end(request.method === 'HEAD' ? undefined : content);
        } catch (error) { next(error); }
      });
    },
  };
}
