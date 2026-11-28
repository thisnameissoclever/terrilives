import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

import { CURRENT_SAVE_VERSION } from '../src/storage/save-header.js';
import { afterEach, describe, expect, it, vi } from 'vitest';

const PRIMARY = 'terri-save-1.bin';
const BACKUP = 'terri-save-1.v1-backup.bin';
const V2_BACKUP = 'terri-save-1.v2-backup.bin';
const V3_BACKUP = 'terri-save-1.v3-backup.bin';
const V4_BACKUP = 'terri-save-1.v4-backup.bin';
const V5_BACKUP = 'terri-save-1.v5-backup.bin';
const V6_BACKUP = 'terri-save-1.v6-backup.bin';
const V7_BACKUP = 'terri-save-1.v7-backup.bin';
const v7 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 7, 0, 29, 128, 0, 0, 0, 1]);
// Synthetic storage fixtures: valid wire prefixes plus arbitrary payloads, not loadable snapshots.
const v1 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 1, 0, 17, 0, 255]);
const v2 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 2, 0, 29, 128]);
const v3 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 3, 0, 29, 128, 0]);
const v4 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 4, 0, 29, 128, 0, 0]);
const v5 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 5, 0, 29, 128, 0, 0, 0]);
const v6 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 6, 0, 29, 128, 0, 0, 0, 1]);
const V8_BACKUP = 'terri-save-1.v8-backup.bin';
const v8 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 8, 0, 29, 128, 0, 0, 0, 1]);
const V9_BACKUP = 'terri-save-1.v9-backup.bin';
const v9 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 9, 0, 29, 128, 0, 0, 0, 1]);
const v10 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 10, 0, 29, 128, 0, 0, 0, 1]);
const V10_BACKUP = 'terri-save-1.v10-backup.bin';
const v11 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 11, 0, 29, 128, 0, 0, 0, 1]);
const V11_BACKUP = 'terri-save-1.v11-backup.bin';
const v12 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 12, 0, 29, 128, 0, 0, 0, 1]);
const V12_BACKUP = 'terri-save-1.v12-backup.bin';
const v13 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 13, 0, 29, 128, 0, 0, 0, 1]);
const V13_BACKUP = 'terri-save-1.v13-backup.bin';
const v14 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 14, 0, 29, 128, 0, 0, 0, 1]);
const V14_BACKUP = 'terri-save-1.v14-backup.bin';
const v15 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 15, 0, 29, 128, 0, 0, 0, 1]);
const V15_BACKUP = 'terri-save-1.v15-backup.bin';
const V16_BACKUP = 'terri-save-1.v16-backup.bin';
const v16 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 16, 0, 29, 128, 0, 0, 0, 1]);
const v17 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 17, 0, 29, 128, 0, 0, 0, 1]);
const V17_BACKUP = 'terri-save-1.v17-backup.bin';
const V18_BACKUP = 'terri-save-1.v18-backup.bin';
const v18 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 18, 0, 29, 128, 0, 0, 0, 1]);
const v20 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 20, 0, 29, 128, 0, 0, 0, 1]);
const v21 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 21, 0, 29, 128, 0, 0, 0, 1]);
const v22 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 22, 0, 29, 128, 0, 0, 0, 1]);
const current = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, CURRENT_SAVE_VERSION, 0, 29, 128, 0, 0, 0, 1]);
const v32 = new Uint8Array([...current.slice(0, 8), 32, 0, 29, 128, 0, 0, 0, 1]);
const v32WithHobby = new Uint8Array([...v32, 1, 3, 8]);
const V32_BACKUP = 'terri-save-1.v32-backup.bin';
const V32_SECOND_BACKUP = 'terri-save-1.v32-2-backup.bin';
const v30 = new Uint8Array([...current.slice(0, 8), 30, 0, 29, 128, 0, 0, 0, 1]);
const v29 = new Uint8Array([...current.slice(0, 8), 29, 0, 29, 128, 0, 0, 0, 1]);
const v28 = new Uint8Array([...current.slice(0, 8), 28, 0, 29, 128, 0, 0, 0, 1]);
const v27 = new Uint8Array([...current.slice(0, 8), 27, 0, 29, 128, 0, 0, 0, 1]);
const V20_BACKUP = 'terri-save-1.v20-backup.bin';
const V21_BACKUP = 'terri-save-1.v21-backup.bin';
const v23 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 23, 0, 29]);
const v24 = new Uint8Array([...current.slice(0, 8), 24, 0, 164, 220, 210, 228, 250, 221, 197, 136, 81, 38]);
const editableV24 = new Uint8Array([...current.slice(0, 8), 24, 0, 174, 199, 139, 189, 133, 195, 228, 148, 114, 38]);
const v25 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 25, 0, 29]);
const v26 = new Uint8Array([...current.slice(0, 8), 26, 0, 29]);
const V22_BACKUP = 'terri-save-1.v22-backup.bin';
const V23_BACKUP = 'terri-save-1.v23-backup.bin';

const V19_BACKUP = 'terri-save-1.v19-backup.bin';
const v19 = new Uint8Array([84, 69, 82, 82, 73, 83, 65, 86, 19, 0, 29, 128, 0, 0, 0, 1]);

type Response = { id: number; ok: boolean; bytes?: ArrayBuffer | null; error?: string };

/** Emulates only the browser filesystem. The production worker handles requests. */
async function workerSlot(initial: Uint8Array | null = v1) {
  const files = new Map<string, Uint8Array>();
  if (initial) files.set(PRIMARY, initial.slice());
  const events: string[] = [];
  const fail = { file: '', phase: '' };
  const root = {
    async getFileHandle(name: string, options?: { create?: boolean }) {
      events.push(`open ${name}`);
      if (!files.has(name)) {
        if (!options?.create) throw new DOMException('missing', 'NotFoundError');
        files.set(name, new Uint8Array());
      }
      return {
        async getFile() {
          if (fail.file === name && fail.phase === 'read') throw new Error('read denied');
          return { async arrayBuffer() { return files.get(name)!.slice().buffer; } };
        },
        async createWritable() {
          events.push(`writable ${name}`);
          if (fail.file === name && fail.phase === 'open') throw new Error('open denied');
          let staged = new Uint8Array();
          return {
            async write(bytes: ArrayBuffer) {
              events.push(`write ${name}`);
              if (fail.file === name && fail.phase === 'write') throw new Error('disk full');
              staged = new Uint8Array(bytes).slice();
            },
            async close() {
              events.push(`close ${name}`);
              if (fail.file === name && fail.phase === 'close') throw new Error('close failed');
              files.set(name, staged);
            },
            async abort() { events.push(`abort ${name}`); },
          };
        },
      };
    },
    async removeEntry(name: string) {
      events.push(`remove ${name}`);
      if (!files.delete(name)) throw new DOMException('missing', 'NotFoundError');
    },
  };
  let lockTail = Promise.resolve();
  const locks = {
    request: vi.fn((_name: string, callback: () => Promise<void>) => {
      const result = lockTail.then(callback);
      lockTail = result.catch(() => undefined);
      return result;
    }),
  };
  async function connect(legacy: false | 'v2' | 'v3' | 'v4' | 'v5' | 'v6' | 'v7' | 'v8' | 'v9' | 'v10' | 'v11' | 'v12' | 'v13' | 'v14' | 'v15' | 'v16' | 'v17' | 'v18' | 'v19' | 'v20' | 'v21' | 'v22' | 'v23' = false) {
    const waiting = new Map<number, (response: Response) => void>();
    const port = {
      onmessage: null as ((event: { data: unknown }) => void) | null,
      postMessage(response: Response) { waiting.get(response.id)!(response); },
    };
    vi.stubGlobal('self', port);
    vi.stubGlobal('navigator', { storage: { getDirectory: async () => root }, locks });
    vi.resetModules();
    if (legacy === 'v2') await import('./fixtures/v2-worker/save-worker.js');
    else if (legacy === 'v3') await import('./fixtures/v3-worker/save-worker.js');
    else if (legacy === 'v4') await import('./fixtures/v4-worker/save-worker.js');
    else if (legacy === 'v5') await import('./fixtures/v5-worker/save-worker.js');
    else if (legacy === 'v6') await import('./fixtures/v6-worker/save-worker.js');
    else if (legacy === 'v7') await import('./fixtures/v7-worker/save-worker.js');
    else if (legacy === 'v8') await import('./fixtures/v8-worker/save-worker.js');
    else if (legacy === 'v9') await import('./fixtures/v9-worker/save-worker.js');
    else if (legacy === 'v10') await import('./fixtures/v10-worker/save-worker.js');
    else if (legacy === 'v11') await import('./fixtures/v11-worker/save-worker.js');
    else if (legacy === 'v12') await import('./fixtures/v12-worker/save-worker.js');
    else if (legacy === 'v13') await import('./fixtures/v13-worker/save-worker.js');
    else if (legacy === 'v14') await import('./fixtures/v14-worker/save-worker.js');
    else if (legacy === 'v15') await import('./fixtures/v15-worker/save-worker.js');
    else if (legacy === 'v16') await import('./fixtures/v16-worker/save-worker.js');
    else if (legacy === 'v17') await import('./fixtures/v17-worker/save-worker.js');
    else if (legacy === 'v18') await import('./fixtures/v18-worker/save-worker.js');
    else if (legacy === 'v19') await import('./fixtures/v19-worker/save-worker.js');
    else if (legacy === 'v20') await import('./fixtures/v20-worker/save-worker.js');
    else if (legacy === 'v21') await import('./fixtures/v21-worker/save-worker.js');
    else if (legacy === 'v22') await import('./fixtures/v22-worker/save-worker.js');
    else if (legacy === 'v23') await import('./fixtures/v23-worker/save-worker.js');
    else await import('../src/storage/save-worker.js');
    let id = 0;
    function request(kind: 'load' | 'save' | 'clear', bytes: Uint8Array = current): Promise<Response> {
      const requestId = ++id;
      return new Promise((resolve) => {
        waiting.set(requestId, resolve);
        port.onmessage!({ data: { id: requestId, kind, bytes: bytes.slice().buffer } });
      });
    }
    return request;
  }
  const request = await connect();
  return { files, events, fail, request, connect, locks };
}

afterEach(() => vi.unstubAllGlobals());

describe('save worker recovery backup', () => {
  it.each([
    ['save-header.ts', '069188a9e0d375da16f7e788bd2f592686aa4c1fbbbf333ed5bf92b05dbc1089'],
    ['save-worker.ts', '4bcaee5121444aa09371033aaf9d24ae14b01eff87aa22f0e43bd2969dd1f0e1'],
  ])('retains the exact published V23 %s source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v23-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([v23, v24, editableV24, v25, v26, v27, v28, v29, v30])('preserves recent source bytes and refuses the older published writer', async previous => {
    const version = previous[8], backup = `terri-save-1.v${version}-backup.bin`;
    const slot = await workerSlot(previous);
    const cached = await slot.connect('v23');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(backup)).toEqual(previous);
    expect(slot.events.indexOf(`close ${backup}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
    expect(await cached('save', v23)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  describe('V32 recovery with both historical producers', () => {
    it.each([[v32, v32WithHobby], [v32WithHobby, v32]])(
      'keeps distinct V32 originals and reuses an exact backup after reconnecting',
      async (first, second) => {
        const slot = await workerSlot(first);
        expect(await slot.request('save')).toMatchObject({ ok: true });
        expect(slot.files.get(V32_BACKUP)).toEqual(first);

        slot.files.set(PRIMARY, second);
        slot.events.length = 0;
        expect(await slot.request('save')).toMatchObject({ ok: true });
        expect(slot.files.get(V32_BACKUP)).toEqual(first);
        expect(slot.files.get(V32_SECOND_BACKUP)).toEqual(second);
        expect(slot.events.indexOf(`close ${V32_SECOND_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));

        slot.files.set(PRIMARY, first);
        expect(await (await slot.connect())('save')).toMatchObject({ ok: true });
        slot.files.set(PRIMARY, second);
        expect(await (await slot.connect())('save')).toMatchObject({ ok: true });
        expect(slot.events.filter(event => /^writable terri-save-1\.v32/.test(event))).toEqual([`writable ${V32_SECOND_BACKUP}`]);
      },
    );

    it('keeps a new V32 original whose length matches an existing backup', async () => {
      const source = v32WithHobby.slice();
      source[source.length - 1] = 9;
      const slot = await workerSlot(source);
      slot.files.set(V32_BACKUP, v32);
      slot.files.set(V32_SECOND_BACKUP, v32WithHobby);
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get(V32_BACKUP)).toEqual(v32);
      expect(slot.files.get(V32_SECOND_BACKUP)).toEqual(v32WithHobby);
      expect(slot.files.get('terri-save-1.v32-3-backup.bin')).toEqual(source);
    });

    it('keeps the original slot and first V32 backup if writing a sibling fails', async () => {
      const slot = await workerSlot(v32WithHobby);
      slot.files.set(V32_BACKUP, v32);
      slot.fail.file = V32_SECOND_BACKUP;
      slot.fail.phase = 'close';
      expect(await slot.request('save')).toMatchObject({ ok: false, error: 'close failed' });
      expect(slot.files.get(PRIMARY)).toEqual(v32WithHobby);
      expect(slot.files.get(V32_BACKUP)).toEqual(v32);
      expect(slot.files.has(V32_SECOND_BACKUP)).toBe(false);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);

      slot.fail.file = '';
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get(V32_SECOND_BACKUP)).toEqual(v32WithHobby);
    });
  });

  it.each(['open', 'write', 'close'])('keeps V24 when its backup %s fails', async phase => {
    const slot = await workerSlot(v24), backup = 'terri-save-1.v24-backup.bin';
    slot.fail.file = backup; slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v24);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(backup)).toEqual(v24);
  });

  it('keeps V23 when its recovery backup could not be written', async () => {
    const slot = await workerSlot(v23);
    slot.fail.file = V23_BACKUP;
    slot.fail.phase = 'write';
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v23);
    expect(slot.files.has(V23_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  describe.each([
    [22, 'presence-v22/new-game-day-one-noon.sav', 'pool-v22/pool-idle-approach.bin'],
    [23, 'published-v23/day-two.sav', 'private-editable/bath-v23.sav'],
  ] as const)('V%i recovery with both historical producers', (version, publishedPath, editablePath) => {
    function fixture(path: string): Uint8Array {
      return new Uint8Array(readFileSync(new URL(`../../crates/terri-wasm/tests/fixtures/${path}`, import.meta.url)));
    }
    const published = fixture(publishedPath);
    const editable = fixture(editablePath);
    const genericName = `terri-save-1.v${version}-backup.bin`;

    it.each([
      ['published', published, editable],
      ['editable', editable, published],
    ] as const)('retains the %s original after migration, rotation, clear and reentry', async (family, source, other) => {
      const slot = await workerSlot(source);
      const sibling = `terri-save-1.v${version}-${family}-backup.bin`;
      slot.files.set(genericName, other);
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.events.indexOf(`close ${sibling}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get('terri-save-1.previous.bin')).toEqual(current);
      expect(await slot.request('clear')).toMatchObject({ ok: true });
      slot.files.set(PRIMARY, source);
      expect(await (await slot.connect())('save')).toMatchObject({ ok: true });
      expect(slot.events.filter(event => event === `writable ${sibling}`)).toHaveLength(1);
      expect(slot.files.get(sibling)).toEqual(source);
      expect(slot.files.get(genericName)).toEqual(other);
    });

    it('refuses a conflicting sibling or an incomplete fingerprint without touching either backup', async () => {
      const slot = await workerSlot(editable);
      const sibling = `terri-save-1.v${version}-editable-backup.bin`;
      slot.files.set(genericName, published);
      for (const bad of [published, editable.slice(0, 17), new Uint8Array([...editable.slice(0, 10), ...Array(9).fill(255), 2])]) {
        slot.files.set(sibling, bad);
        expect(await slot.request('save')).toMatchObject({ ok: false });
        expect(slot.files.get(sibling)).toEqual(bad);
        expect(slot.files.get(PRIMARY)).toEqual(editable);
        expect(slot.files.get(genericName)).toEqual(published);
      }
      expect(slot.events.some(event => event.startsWith('writable '))).toBe(false);
    });

    it('preserves the original and retries when the sibling write fails', async () => {
      const slot = await workerSlot(editable);
      const sibling = `terri-save-1.v${version}-editable-backup.bin`;
      slot.files.set(genericName, published);
      slot.fail.file = sibling;
      slot.fail.phase = 'close';
      expect(await slot.request('save')).toMatchObject({ ok: false, error: 'close failed' });
      expect(slot.files.has(sibling)).toBe(false);
      expect(slot.files.get(PRIMARY)).toEqual(editable);
      slot.fail.file = '';
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get(sibling)).toEqual(editable);
      expect(slot.files.get(genericName)).toEqual(published);
    });
  });

  it.each([[v24, editableV24], [editableV24, v24]])(
    'preserves both V24 files when the recovery copy belongs to the other format',
    async (original, backup) => {
      const slot = await workerSlot(original), backupName = 'terri-save-1.v24-backup.bin';
      slot.files.set(backupName, backup);
      expect(await slot.request('save')).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(original);
      expect(slot.files.get(backupName)).toEqual(backup);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    },
  );

  it.each([v24.slice(0, 17), new Uint8Array([...v24.slice(0, 18), 80, 38])])(
    'leaves an unrecognized V24 slot untouched until an explicit clear',
    async original => {
      const slot = await workerSlot(original);
      expect(await slot.request('load')).toMatchObject({ ok: true, bytes: original.buffer });
      expect(await slot.request('save')).toMatchObject({ ok: false });
      expect([...slot.files.keys()]).toEqual([PRIMARY]);
      expect(slot.files.get(PRIMARY)).toEqual(original);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
      expect(await slot.request('clear')).toMatchObject({ ok: true });
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get(PRIMARY)).toEqual(current);
    },
  );

  it('protects a V34 slot from automatic replacement by the current writer', async () => {
    const preview = new Uint8Array([...current.slice(0, 8), 34, 0, 29, 128, 0, 0, 0, 1]);
    const slot = await workerSlot(preview);
    expect(await slot.request('load')).toMatchObject({ ok: true, bytes: preview.buffer });
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect([...slot.files.keys()]).toEqual([PRIMARY]);
    expect(slot.files.get(PRIMARY)).toEqual(preview);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([v24, editableV24, v25, v26, v27, v28, v29, v30])('refuses historical bytes sent to the current writer', async older => {
    const slot = await workerSlot(v23);
    expect(await slot.request('save', older)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v23);
    expect(slot.events).toEqual([]);
  });
  it.each([
    ['save-header.ts', '57c09cc3eca1692b851b937da825dc44a99a04fee94c60b3c83b64bf68b9ee94'],
    ['save-worker.ts', 'ad8bd0b1c3e08978391014825a0f217bc08127a4fdbacf3467509b0ef0ae707c'],
  ])('retains the exact published V18 %s source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v18-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([
    ['save-header.ts', '69dcda1f01c72f6a386e817a90499b367707f241059a76aa089986ab44cbf405'],
    ['save-worker.ts', 'fbe97a4a392da6110ec16206a5156652d55554f8c61b64c36852d25c25e1dafb'],
  ])('retains the exact published V19 %s source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v19-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([
    ['save-header.ts', '069188a9e0d375da16f7e788bd2f592686aa4c1fbbbf333ed5bf92b05dbc1089'],
    ['save-worker.ts', '4bcaee5121444aa09371033aaf9d24ae14b01eff87aa22f0e43bd2969dd1f0e1'],
  ])('retains the exact V23 %s source from the branch', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v23-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([
    ['new-game-thursday-noon', 7769, 'c0fcae1fd194cd15fca274afcc7216a79e6b6c5077135fd3fb029f32a9a59126'],
    ['two-reviewed-weeks-tuesday-noon', 9786, '00a7e0528e30865f1123f500540ba96edf0574d68aeaeb9f0b67b741ec6c8cd2'],
  ])("keeps the V23 %s bytes before writing the current schema", async (name, length, digest) => {
    const original = new Uint8Array(readFileSync(new URL(
      `../../crates/terri-wasm/tests/fixtures/career-inputs-v23/${name}.sav`, import.meta.url)));
    expect(original).toHaveLength(Number(length));
    expect(createHash('sha256').update(original).digest('hex')).toBe(digest);
    const slot = await workerSlot(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V23_BACKUP)).toEqual(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V23_BACKUP)).toEqual(original);
  });

  it('backs up V23 before a current write and refuses the frozen V23 writer', async () => {
    const original = new Uint8Array([...v23, 91, 17]);
    const slot = await workerSlot(original);
    const cached = await slot.connect('v23');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V23_BACKUP)).toEqual(original);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await cached('save', v23)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(V23_BACKUP)).toEqual(original);
  });

  it.each(['open', 'write', 'close'])('preserves V23 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v23);
    slot.fail.file = V23_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v23);
    expect(slot.files.has(V23_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V23_BACKUP)).toEqual(v23);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it.each([new Uint8Array(), v22, current])('refuses a mismatched V23 recovery copy', async (backup) => {
    const slot = await workerSlot(v23);
    slot.files.set(V23_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v23);
    expect(slot.files.get(V23_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([
    ['save-header.ts', '39c52f7b2a48a7fc661fb4b359b401913180f3fa66ede28039a6151480a4ccfc'],
    ['save-worker.ts', '70476d0ea9a7d344290f57d90c710317466ea42f39caa2b48eae3fab0fa4e4e1'],
  ])('retains the exact V22 %s source from main', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v22-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([
    ['new-game-day-one-noon', 6168, 'e9821911a02fcf3d199c8e5c08e9f92192452f15b2f3c6ed8b7d623562355095'],
    ['new-game-two-days-evening', 7213, '56453a6147b51bd2daeecab7304dfdd568a501d31007c7cd1aa5efde300ba04b'],
  ])("keeps main's V22 %s bytes before writing the current format", async (name, length, digest) => {
    const original = new Uint8Array(readFileSync(new URL(
      `../../crates/terri-wasm/tests/fixtures/presence-v22/${name}.sav`, import.meta.url)));
    expect(original).toHaveLength(Number(length));
    expect(createHash('sha256').update(original).digest('hex')).toBe(digest);
    const slot = await workerSlot(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V22_BACKUP)).toEqual(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V22_BACKUP)).toEqual(original);
  });

  it('backs up V22 before the current write and refuses the frozen V22 writer', async () => {
    const original = new Uint8Array([...v22, 91, 17]);
    const slot = await workerSlot(original);
    const cached = await slot.connect('v22');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V22_BACKUP)).toEqual(original);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await cached('save', v22)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(V22_BACKUP)).toEqual(original);
  });

  it.each(['open', 'write', 'close'])('preserves V22 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v22);
    slot.fail.file = V22_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v22);
    expect(slot.files.has(V22_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V22_BACKUP)).toEqual(v22);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it.each([new Uint8Array(), v21, current])('refuses a mismatched V22 recovery copy', async (backup) => {
    const slot = await workerSlot(v22);
    slot.files.set(V22_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v22);
    expect(slot.files.get(V22_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([
    ['save-header.ts', '486996b1831a702d894ad10c9a405bb81d2c4dc56db9a21b4bd553b542320112'],
    ['save-worker.ts', 'c1eaa927aece74d26c03c7fb211e676fdf0fc237c564f3faabc02a1df74cf4d8'],
  ])('retains the exact V21 %s source from main', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v21-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([
    ['two-days-tim-at-work', 7064, 'd0580d3dad893a66153c8b9137ee3ac8d2d8eca896ef00376f1bd6ab5ad2854d'],
    ['night-shift-open', 6448, 'dbf48c6764c64adf458065def6641c06eda421b9614f576afbdeb75c53df8ac8'],
    ['double-bed-in-yard', 6145, 'd6d29f37f417cff803dd5bb70afc6095787ee3da0b4bbd678b74f5adb6c2fa50'],
  ])("keeps main's V21 %s bytes before writing the current format", async (name, length, digest) => {
    const original = new Uint8Array(readFileSync(new URL(
      `../../crates/terri-wasm/tests/fixtures/bills-v21/${name}.sav`, import.meta.url)));
    expect(original).toHaveLength(Number(length));
    expect(createHash('sha256').update(original).digest('hex')).toBe(digest);
    const slot = await workerSlot(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V21_BACKUP)).toEqual(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V21_BACKUP)).toEqual(original);
  });

  it('backs up V21 before the current write and refuses the frozen V21 writer', async () => {
    const original = new Uint8Array([...v21, 91, 17]);
    const slot = await workerSlot(original);
    const cached = await slot.connect('v21');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V21_BACKUP)).toEqual(original);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await cached('save', v21)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(V21_BACKUP)).toEqual(original);
  });

  it.each(['open', 'write', 'close'])('preserves V21 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v21);
    slot.fail.file = V21_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v21);
    expect(slot.files.has(V21_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V21_BACKUP)).toEqual(v21);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it.each([new Uint8Array(), v20, current])('refuses a mismatched V21 recovery copy', async (backup) => {
    const slot = await workerSlot(v21);
    slot.files.set(V21_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v21);
    expect(slot.files.get(V21_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([
    ['save-header.ts', 'd77ef11ae75958328cf23abfa637f869663c51e3bd5896fbba78165424328949'],
    ['save-worker.ts', 'fbfe7e570919dde5620a36268aa86c8212139a285406d6b8f047a7b5f56d1108'],
  ])('retains the exact V20 %s source from main', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v20-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each([
    ['shipped-household', 7523, '3715a80e8d67e12853c128bfbaedda42bcce3f9642b45dfe1f158edda4e4174c'],
    ['queued-setting', 7202, '7bc82c6506050b2f7dd1e0536c9c5205dbc87027bc715f508d4ef22ebf7f9aec'],
  ])('keeps main\'s V20 %s bytes before writing the current format', async (name, length, digest) => {
    const original = new Uint8Array(readFileSync(new URL(
      `../../crates/terri-wasm/tests/fixtures/shifts-v20/${name}.sav`, import.meta.url)));
    expect(original).toHaveLength(Number(length));
    expect(createHash('sha256').update(original).digest('hex')).toBe(digest);
    const slot = await workerSlot(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V20_BACKUP)).toEqual(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V20_BACKUP)).toEqual(original);
  });

  it('backs up V20 before the current write and refuses the frozen V20 writer', async () => {
    const original = new Uint8Array([...v20, 91, 17]);
    const slot = await workerSlot(original);
    const cached = await slot.connect('v20');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V20_BACKUP)).toEqual(original);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await cached('save', v20)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(V20_BACKUP)).toEqual(original);
  });

  it.each(['open', 'write', 'close'])('preserves V20 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v20);
    slot.fail.file = V20_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v20);
    expect(slot.files.has(V20_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V20_BACKUP)).toEqual(v20);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it.each([new Uint8Array(), v19, current])('refuses a mismatched V20 recovery copy', async (backup) => {
    const slot = await workerSlot(v20);
    slot.files.set(V20_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v20);
    expect(slot.files.get(V20_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([
    ['initial', 5380, '71b40659bdad1946f7f5d79d55362a555133481e1161940cc2ccb92d1f4b6ed2'],
    ['running-fight', 6020, '0193fbfcfe7c0934f47dfa2db8e0e82fd7d0d11369a5820bee12748bf04a4c45'],
  ])('preserves authentic published V19 %s bytes before writing the current format', async (name, length, digest) => {
    const original = new Uint8Array(readFileSync(new URL(
      `../../crates/terri-wasm/tests/fixtures/published-v19/${name}.sav`, import.meta.url)));
    expect(original).toHaveLength(Number(length));
    expect(createHash('sha256').update(original).digest('hex')).toBe(digest);
    const slot = await workerSlot(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V19_BACKUP)).toEqual(original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V19_BACKUP)).toEqual(original);
  });

  it('backs up V19 before the current write and refuses the frozen V19 writer', async () => {
    const original = new Uint8Array([...v19, 91, 17]);
    const slot = await workerSlot(original);
    const cached = await slot.connect('v19');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V19_BACKUP)).toEqual(original);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await cached('save', v19)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(V19_BACKUP)).toEqual(original);
  });

  it.each([new Uint8Array(), v18, current])('refuses a mismatched V19 recovery copy', async (backup) => {
    const slot = await workerSlot(v19);
    slot.files.set(V19_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v19);
    expect(slot.files.get(V19_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it('backs up V18 before the current write and refuses a cached V18 writer', async () => {
    const slot = await workerSlot(v18);
    const cached = await slot.connect('v18');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V18_BACKUP)).toEqual(v18);
    expect(slot.events.indexOf(`close ${V18_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
    expect(await cached('save', v18)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(V18_BACKUP)).toEqual(v18);
  });

  it.each(['open', 'write', 'close'])('preserves V18 after backup %s failure', async (phase) => {
    const slot = await workerSlot(v18);
    slot.fail.file = V18_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v18);
    expect(slot.files.has(V18_BACKUP)).toBe(false);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V18_BACKUP)).toEqual(v18);
  });

  it.each([
    ['save-header.ts', 'f3b1fde1b4a3c5401b41f8f3007255520579019d9e1b8dbea79bd7a20e71b337'],
    ['save-worker.ts', '6d44a3e5a2126bd8a829643c5df9820de349633db8c22562e35d10533346ee91'],
  ])('retains the exact published V17 %s source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v17-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it('backs up V17 before the current write and refuses a cached V17 writer', async () => {
    const slot = await workerSlot(v17);
    slot.files.set(V16_BACKUP, v16);
    const cached = await slot.connect('v17');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V17_BACKUP)).toEqual(v17);
    expect(slot.events.indexOf(`close ${V17_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
    slot.events.length = 0;
    expect(await cached('save', v17)).toMatchObject({ ok: false });
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.events).not.toContain(`writable ${V17_BACKUP}`);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.has(PRIMARY)).toBe(false);
    expect(slot.files.get(V17_BACKUP)).toEqual(v17);
    expect(slot.files.get(V16_BACKUP)).toEqual(v16);
  });

  it.each(['open', 'write', 'close'])('preserves V17 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v17);
    slot.fail.file = V17_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v17);
    expect(slot.files.has(V17_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V17_BACKUP)).toEqual(v17);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it('keeps a V17 save written by main before a real current write', async () => {
    const { default: init, SimHandle } = await import('../src/wasm/terri_wasm.js');
    await init({ module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm') });
    const previous = new Uint8Array(readFileSync(new URL(
      '../../crates/terri-wasm/tests/fixtures/job-search-v17/job-search-off.sav', import.meta.url)));
    expect([...previous.slice(8, 10)]).toEqual([17, 0]);
    const sim = SimHandle.from_lot();
    try {
      expect(sim.load_bytes(previous)).toBe(true);
      const current = sim.save_bytes();
      expect([...current.slice(8, 10)]).toEqual([CURRENT_SAVE_VERSION, 0]);
      const slot = await workerSlot(previous);
      const cached = await slot.connect('v17');
      expect(await slot.request('save', current)).toMatchObject({ ok: true });
      expect(slot.files.get(V17_BACKUP)).toEqual(previous);
      expect(slot.events.indexOf(`close ${V17_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
      expect(await cached('save', previous)).toMatchObject({ ok: false });
      expect(new Uint8Array((await slot.request('load')).bytes!)).toEqual(current);
      expect(await slot.request('clear')).toMatchObject({ ok: true });
      expect(slot.files.get(V17_BACKUP)).toEqual(previous);
    } finally { sim.free(); }
  });

  it.each([new Uint8Array(), v16, current])('refuses an invalid V17 recovery header', async (backup) => {
    const slot = await workerSlot(v17);
    slot.files.set(V17_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v17);
    expect(slot.files.get(V17_BACKUP)).toEqual(backup);
  });

  it.each([
    ['save-header.ts', 'ef25dd424a81c04c127c921ad183c7171831718255683a6b7ae938047f93be93'],
    ['save-worker.ts', '6a68da2d101176c7ef796ea46be4c2cc7ffd52c14601f561b861be8804b3eb6e'],
  ])('retains the exact published V16 %s source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v16-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it('backs up V16 before the current write and refuses a cached V16 writer', async () => {
    const slot = await workerSlot(v16);
    slot.files.set(V15_BACKUP, v15);
    const cached = await slot.connect('v16');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V16_BACKUP)).toEqual(v16);
    expect(slot.events.indexOf(`close ${V16_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
    slot.events.length = 0;
    expect(await cached('save', v16)).toMatchObject({ ok: false });
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.events).not.toContain(`writable ${V16_BACKUP}`);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.has(PRIMARY)).toBe(false);
    expect(slot.files.get(V16_BACKUP)).toEqual(v16);
    expect(slot.files.get(V15_BACKUP)).toEqual(v15);
  });

  it.each(['sparse-person-active', 'funded-fresh'])(
    'backs up authentic published V16 %s bytes before a current write', async (name) => {
      const previous = new Uint8Array(readFileSync(new URL(
        `../../crates/terri-wasm/tests/fixtures/room-transport-v16/${name}.sav`, import.meta.url)));
      expect([...previous.slice(8, 10)]).toEqual([16, 0]);
      const slot = await workerSlot(previous);
      const cached = await slot.connect('v16');
      expect(await slot.request('save', current)).toMatchObject({ ok: true });
      expect(slot.files.get(V16_BACKUP)).toEqual(previous);
      expect(slot.events.indexOf(`close ${V16_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
      expect(await cached('save', previous)).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(current);
      expect(await slot.request('clear')).toMatchObject({ ok: true });
      expect(slot.files.get(V16_BACKUP)).toEqual(previous);
    },
  );

  it.each(['open', 'write', 'close'])('preserves V16 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v16);
    slot.fail.file = V16_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v16);
    expect(slot.files.has(V16_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V16_BACKUP)).toEqual(v16);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it.each(['open', 'write', 'close'])('retains V16 recovery after primary %s failure', async (phase) => {
    const slot = await workerSlot(v16);
    slot.fail.file = PRIMARY;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(V16_BACKUP)).toEqual(v16);
    expect(slot.files.get(PRIMARY)).toEqual(v16);
  });

  it.each([new Uint8Array(), v15, current])('refuses an invalid V16 recovery header', async (backup) => {
    const slot = await workerSlot(v16);
    slot.files.set(V16_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v16);
    expect(slot.files.get(V16_BACKUP)).toEqual(backup);
  });

  it.each([
    ['save-header.ts', '8a2e1a607a8f27029326276cd92f95e7e35a5bff0e9a99ee77a62db6ece17a9d'],
    ['save-worker.ts', '5e4894bdb24fd6c8b31895ae8d66e88012c06cbcac7d96f47935ecfe64de5f1f'],
  ])('retains the exact published V15 %s source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v15-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it('backs up V15 before the current write and preserves both recovery versions through New game', async () => {
    const slot = await workerSlot(v15);
    slot.files.set(V14_BACKUP, v14);
    const cached = await slot.connect('v15');
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V15_BACKUP)).toEqual(v15);
    expect(slot.events.indexOf(`close ${V15_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
    slot.events.length = 0;
    expect(await cached('save', v15)).toMatchObject({ ok: false });
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.events).not.toContain(`writable ${V15_BACKUP}`);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.has(PRIMARY)).toBe(false);
    expect(slot.files.get(V15_BACKUP)).toEqual(v15);
    expect(slot.files.get(V14_BACKUP)).toEqual(v14);
  });

  it.each(['fresh', 'chat-queued', 'chat-approaching', 'chat-waiting-owned',
    'chat-waiting-arrived', 'chat-waiting-private', 'chat-talking',
    'chat-talking-later-identical', 'chat-suspended'])(
    'backs up authentic published V15 %s before a synthetic current write', async (name) => {
      const previous = new Uint8Array(readFileSync(new URL(
        `../../crates/terri-wasm/tests/fixtures/room-identities-v15/${name}.sav`, import.meta.url)));
      const slot = await workerSlot(previous);
      const cached = await slot.connect('v15');
      expect(await slot.request('save', current)).toMatchObject({ ok: true });
      expect(slot.files.get(V15_BACKUP)).toEqual(previous);
      expect(slot.events.indexOf(`close ${V15_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
      expect(await cached('save', previous)).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(current);
      expect(await slot.request('clear')).toMatchObject({ ok: true });
      expect(slot.files.get(V15_BACKUP)).toEqual(previous);
    },
  );

  it.each(['open', 'write', 'close'])('keeps the V15 primary after recovery %s failure', async (phase) => {
    const slot = await workerSlot(v15);
    slot.fail.file = V15_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v15);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each(['open', 'write', 'close'])('retains exact V15 recovery after primary %s failure', async (phase) => {
    const slot = await workerSlot(v15);
    slot.fail.file = PRIMARY;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(V15_BACKUP)).toEqual(v15);
    expect(slot.files.get(PRIMARY)).toEqual(v15);
  });

  it.each([new Uint8Array(), v14, current])('refuses an invalid V15 recovery header', async (backup) => {
    const slot = await workerSlot(v15);
    slot.files.set(V15_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v15);
    expect(slot.files.get(V15_BACKUP)).toEqual(backup);
  });
  it.each([
    ['save-header.ts', 'ebc5f6d48a64ab62baaec5674cbc89a84677955980dd43bdbb33742246f5b440'],
    ['save-worker.ts', '2cbf4a00e13f49a4b45f6f11a8b8615d51e41c6975123f4802491cf79439a108'],
  ])('keeps the frozen V14 %s byte-identical to its source', (name, digest) => {
    const bytes = readFileSync(new URL(`./fixtures/v14-worker/${name}`, import.meta.url));
    expect(createHash('sha256').update(bytes).digest('hex')).toBe(digest);
  });

  it.each(['fresh', 'lived', 'cleaning-ordered', 'outdoor-boards'])(
    'preserves the complete historical V14 %s save before writing a synthetic current header', async (name) => {
      const previous = new Uint8Array(readFileSync(new URL(
        `../../crates/terri-wasm/tests/fixtures/room-identities-v14/${name}.sav`, import.meta.url)));
      const slot = await workerSlot(previous);
      expect(await slot.request('save', current)).toMatchObject({ ok: true });
      expect(slot.files.get(V14_BACKUP)).toEqual(previous);
      expect(slot.files.get(PRIMARY)).toEqual(current);
      expect(slot.events.indexOf(`close ${V14_BACKUP}`)).toBeLessThan(
        slot.events.indexOf(`writable ${PRIMARY}`),
      );
      const cached = await slot.connect('v14');
      slot.events.length = 0;
      expect(await cached('save', previous)).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(current);
      expect(slot.files.get(V14_BACKUP)).toEqual(previous);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
      expect(await slot.request('clear')).toMatchObject({ ok: true });
      expect(slot.files.has(PRIMARY)).toBe(false);
      expect(slot.files.get(V14_BACKUP)).toEqual(previous);
    },
  );

  it('the frozen V14 worker rejects outgoing current bytes before reading or writing storage', async () => {
    const slot = await workerSlot(v14);
    const cached = await slot.connect('v14');
    expect(await cached('save', current)).toMatchObject({ ok: false });
    expect(slot.events).toEqual([]);
    expect(slot.files.get(PRIMARY)).toEqual(v14);
  });

  it.each(['open', 'write', 'close'])('preserves V14 after backup %s failure and permits retry', async (phase) => {
    const slot = await workerSlot(v14);
    slot.fail.file = V14_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v14);
    expect(slot.files.has(V14_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V14_BACKUP)).toEqual(v14);
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });

  it.each(['open', 'write', 'close'])('retains V14 and its completed recovery after primary %s failure', async (phase) => {
    const slot = await workerSlot(v14);
    slot.fail.file = PRIMARY;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v14);
    expect(slot.files.get(V14_BACKUP)).toEqual(v14);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(slot.files.get(V14_BACKUP)).toEqual(v14);
    expect(slot.events.filter((event) => event === `writable ${V14_BACKUP}`)).toHaveLength(1);
  });

  it.each([new Uint8Array(), v13, current])('refuses a damaged or mismatched V14 recovery copy', async (backup) => {
    const slot = await workerSlot(v14);
    slot.files.set(V14_BACKUP, backup);
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v14);
    expect(slot.files.get(V14_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it('refuses to replace V14 when its existing recovery copy cannot be read', async () => {
    const slot = await workerSlot(v14);
    slot.files.set(V14_BACKUP, v14);
    slot.fail.file = V14_BACKUP;
    slot.fail.phase = 'read';
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v14);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it('preserves the original V14 recovery across current writes and New game', async () => {
    const slot = await workerSlot(v14);
    const original = new Uint8Array([...v14, 77]);
    slot.files.set(V14_BACKUP, original);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.has(PRIMARY)).toBe(false);
    expect(slot.files.get(V14_BACKUP)).toEqual(original);
    expect(slot.events).not.toContain(`writable ${V14_BACKUP}`);
    expect(await slot.request('load')).toMatchObject({ ok: true, bytes: null });
  });

  it('preserves exact V8 bytes before a current write and refuses a cached V8 overwrite', async () => {
    const slot = await workerSlot(v8);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V8_BACKUP)).toEqual(v8);
    const cached = await slot.connect('v8');
    expect(await cached('save', v8)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(slot.events.indexOf(`close ${V8_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
  });
  it('preserves V7 before a current write and refuses a cached V7 overwrite', async () => {
    const slot = await workerSlot(v7);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V7_BACKUP)).toEqual(v7);
    const cached = await slot.connect('v7');
    expect(await cached('save', v7)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });
  it('preserves V9 before a current write and refuses a cached V9 writer', async () => {
    const slot = await workerSlot(v9);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V9_BACKUP)).toEqual(v9);
    const cached = await slot.connect('v9');
    expect(await cached('save', v9)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });
  it('preserves V10 before a current write and refuses a cached V10 writer', async () => {
    const slot = await workerSlot(v10);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V10_BACKUP)).toEqual(v10);
    const cached = await slot.connect('v10');
    expect(await cached('save', v10)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });
  it('preserves V11 before a current write and refuses a cached V11 writer', async () => {
    const slot = await workerSlot(v11);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V11_BACKUP)).toEqual(v11);
    const cached = await slot.connect('v11');
    expect(await cached('save', v11)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });
  it('preserves V12 before the current write and refuses a cached V12 writer', async () => {
    const slot = await workerSlot(v12);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V12_BACKUP)).toEqual(v12);
    const cached = await slot.connect('v12');
    expect(await cached('save', v12)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });
  it('preserves V13 before the current write and refuses a cached V13 writer', async () => {
    const slot = await workerSlot(v13);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V13_BACKUP)).toEqual(v13);
    const cached = await slot.connect('v13');
    expect(await cached('save', v13)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
  });
  it.each(['local-character-0', 'main-social-active'])(
    'preserves exact %s V9 recovery bytes before writing a real current save', async (name) => {
      const { readFileSync } = await import('node:fs');
      const { default: init, SimHandle } = await import('../src/wasm/terri_wasm.js');
      await init({ module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm') });
      const previous = new Uint8Array(readFileSync(new URL(
        `../../crates/terri-wasm/tests/fixtures/schema-v9/${name}.sav`, import.meta.url)));
      const sim = SimHandle.from_lot();
      try {
        expect(sim.load_bytes(previous)).toBe(true);
        const current = sim.save_bytes();
        const slot = await workerSlot(previous);
        expect(await slot.request('save', current)).toMatchObject({ ok: true });
        expect(slot.files.get(V9_BACKUP)).toEqual(previous);
        const cached = await slot.connect('v9');
        expect(await cached('save', previous)).toMatchObject({ ok: false });
        expect(slot.files.get(PRIMARY)).toEqual(current);
        expect(slot.files.get(V9_BACKUP)).toEqual(previous);
      } finally { sim.free(); }
    },
  );
  it.each(['fresh', 'lived', 'cleaning-ordered', 'outdoor-boards'])(
    'preserves complete V14 %s recovery bytes before writing a real current save', async (name) => {
      const { default: init, SimHandle } = await import('../src/wasm/terri_wasm.js');
      await init({ module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm') });
      const previous = new Uint8Array(readFileSync(new URL(
        `../../crates/terri-wasm/tests/fixtures/room-identities-v14/${name}.sav`, import.meta.url)));
      const sim = SimHandle.from_lot();
      try {
        expect(sim.load_bytes(previous)).toBe(true);
        const current = sim.save_bytes();
        expect(new DataView(current.buffer, current.byteOffset, current.byteLength).getUint16(8, true)).toBe(CURRENT_SAVE_VERSION);
        const slot = await workerSlot(previous);
        expect(await slot.request('save', current)).toMatchObject({ ok: true });
        expect(slot.files.get(V14_BACKUP)).toEqual(previous);
        expect(new Uint8Array((await slot.request('load')).bytes!)).toEqual(current);
        const cached = await slot.connect('v14');
        expect(await cached('save', previous)).toMatchObject({ ok: false });
        expect(slot.files.get(PRIMARY)).toEqual(current);
        expect(await slot.request('clear')).toMatchObject({ ok: true });
        expect(slot.files.has(PRIMARY)).toBe(false);
        expect(slot.files.get(V14_BACKUP)).toEqual(previous);
      } finally { sim.free(); }
    },
  );

  it('stores the current simulation save without changing its bytes', async () => {
    const { readFileSync } = await import('node:fs');
    const { default: init, SimHandle } = await import('../src/wasm/terri_wasm.js');
    await init({ module_or_path: readFileSync('src/wasm/terri_wasm_bg.wasm') });
    const sim = SimHandle.from_lot();
    try {
      const bytes = sim.save_bytes();
      const slot = await workerSlot(null);
      expect(await slot.request('save', bytes)).toMatchObject({ ok: true });
      expect(slot.files.get(PRIMARY)).toEqual(bytes);
      expect(new Uint8Array((await slot.request('load')).bytes!)).toEqual(bytes);
    } finally {
      sim.free();
    }
  });

  it('backs up exact V5 bytes before the first current write', async () => {
    const slot = await workerSlot(v5);
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V5_BACKUP)).toEqual(v5);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(slot.events.indexOf(`close ${V5_BACKUP}`)).toBeLessThan(slot.events.indexOf(`writable ${PRIMARY}`));
  });

  it.each(['open', 'write', 'close'])('preserves V5 after backup %s failure', async (phase) => {
    const slot = await workerSlot(v5);
    slot.fail.file = V5_BACKUP;
    slot.fail.phase = phase;
    expect(await slot.request('save', current)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v5);
    expect(slot.files.has(V5_BACKUP)).toBe(false);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    slot.fail.file = '';
    expect(await slot.request('save', current)).toMatchObject({ ok: true });
    expect(slot.files.get(V5_BACKUP)).toEqual(v5);
  });

  it('the published V5 worker refuses a V6 slot', async () => {
    const slot = await workerSlot(v6);
    const oldWorker = await slot.connect('v5');
    expect(await oldWorker('save', v5)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v6);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });
  it('the previous V6 worker refuses a current slot', async () => {
    const slot = await workerSlot(current);
    const oldWorker = await slot.connect('v6');
    expect(await oldWorker('save', v6)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it('the actual V2 worker refuses a V3 slot installed by a newer tab', async () => {
    const slot = await workerSlot(v3);
    const oldWorker = await slot.connect('v2');
    expect(await oldWorker('save', v2)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v3);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  // [SL-save]: a tab still running the V3 build must not overwrite a V4
  // slot a newer tab wrote.
  it('the actual V3 worker refuses a V4 slot installed by a newer tab', async () => {
    const slot = await workerSlot(v4);
    const oldWorker = await slot.connect('v3');
    expect(await oldWorker('save', v3)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v4);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  // [RC-save]: a tab still running the V4 build must not overwrite a V5
  // slot a newer tab wrote.
  it('the actual V4 worker refuses a V5 slot installed by a newer tab', async () => {
    const slot = await workerSlot(v5);
    const oldWorker = await slot.connect('v4');
    expect(await oldWorker('save', v4)).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v5);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([v1, v2, v3, v4, v5, v6, v7, v8, v9, v10, v11, v12, v13, v14, new Uint8Array([2, 0]), new Uint8Array([...v5.slice(0, 8), CURRENT_SAVE_VERSION + 1, 0])])(
    'refuses non-current outgoing headers before touching storage', async (next) => {
      const slot = await workerSlot(v5);
      expect(await slot.request('save', next)).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(v5);
      expect(slot.events).toEqual([]);
    },
  );

  it.each(['open', 'write', 'close'])(
    'preserves a V2 primary after backup %s failure and allows retry', async (phase) => {
      const slot = await workerSlot(v2);
      slot.fail.file = V2_BACKUP;
      slot.fail.phase = phase;
      expect(await slot.request('save')).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(v2);
      expect(slot.files.has(V2_BACKUP)).toBe(false);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
      slot.fail.file = '';
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get(V2_BACKUP)).toEqual(v2);
    },
  );

  it('keeps both original recovery files immutable through writes and clear', async () => {
    const slot = await workerSlot(v2);
    const original = new Uint8Array([...v2, 42]);
    slot.files.set(BACKUP, v1);
    slot.files.set(V2_BACKUP, original);
    expect(await slot.request('save')).toMatchObject({ ok: true });
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.get(BACKUP)).toEqual(v1);
    expect(slot.files.get(V2_BACKUP)).toEqual(original);
    expect(slot.events).not.toContain(`writable ${V2_BACKUP}`);
    expect(slot.events).not.toContain(`writable ${BACKUP}`);
  });

  it.each([new Uint8Array(), v3, v5])('refuses a damaged or mismatched V4 recovery copy', async (backup) => {
    const slot = await workerSlot(v4);
    slot.files.set(V4_BACKUP, backup);
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v4);
    expect(slot.files.get(V4_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([new Uint8Array(), v2, v4])('refuses a damaged or mismatched V3 recovery copy', async (backup) => {
    const slot = await workerSlot(v3);
    slot.files.set(V3_BACKUP, backup);
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v3);
    expect(slot.files.get(V3_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([new Uint8Array(), v1, v3])('refuses a damaged or mismatched V2 recovery copy', async (backup) => {
    const slot = await workerSlot(v2);
    slot.files.set(V2_BACKUP, backup);
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v2);
    expect(slot.files.get(V2_BACKUP)).toEqual(backup);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it('does not replace V2 when its existing backup cannot be read', async () => {
    const slot = await workerSlot(v2);
    slot.files.set(V2_BACKUP, v2);
    slot.fail.file = V2_BACKUP;
    slot.fail.phase = 'read';
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v2);
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([[v1, BACKUP], [v2, V2_BACKUP], [v3, V3_BACKUP], [v4, V4_BACKUP], [v5, V5_BACKUP], [v6, V6_BACKUP], [v7, V7_BACKUP], [v8, V8_BACKUP], [v9, V9_BACKUP], [v10, V10_BACKUP], [v11, V11_BACKUP], [v12, V12_BACKUP], [v13, V13_BACKUP], [v14, V14_BACKUP], [v15, V15_BACKUP], [v16, V16_BACKUP], [v17, V17_BACKUP], [v18, V18_BACKUP], [v19, V19_BACKUP], [v20, V20_BACKUP], [v21, V21_BACKUP], [v22, V22_BACKUP], [v23, "terri-save-1.v23-backup.bin"], [v24, "terri-save-1.v24-backup.bin"], [v25, "terri-save-1.v25-backup.bin"]] as const)(
    'preserves original historical bytes before a current overwrite', async (previous, backup) => {
      const slot = await workerSlot(previous);
      expect(await slot.request('save', current)).toMatchObject({ ok: true });
      expect(slot.files.get(backup)).toEqual(previous);
      expect(slot.files.get(PRIMARY)).toEqual(current);
      expect(slot.events.indexOf(`close ${backup}`)).toBeLessThan(
        slot.events.indexOf(`writable ${PRIMARY}`),
      );
    },
  );

  it.each([new Uint8Array([1, 0]), new Uint8Array([...v1.slice(0, 8), CURRENT_SAVE_VERSION + 1, 0, 77]),
    new Uint8Array([...v1.slice(0, 8), 0, 0, 77])])(
    'refuses unknown primary headers before a current write', async (previous) => {
      const slot = await workerSlot(previous);
      expect(await slot.request('save', current)).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(previous);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    },
  );

  it.each(['open', 'write', 'close'])(
    'keeps the primary untouched after backup %s failure and makes retry safe',
    async (phase) => {
      const slot = await workerSlot();
      slot.fail.file = BACKUP;
      slot.fail.phase = phase;
      expect(await slot.request('save')).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(v1);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
      expect(slot.files.has(BACKUP)).toBe(false);

      slot.fail.file = '';
      expect(await slot.request('save')).toMatchObject({ ok: true });
      expect(slot.files.get(BACKUP)).toEqual(v1);
      expect(slot.files.get(PRIMARY)).toEqual(current);
    },
  );

  it('closes a byte-exact V1 backup before opening the primary for a current write', async () => {
    const slot = await workerSlot();
    expect(await slot.request('save')).toMatchObject({ ok: true });
    expect(slot.files.get(BACKUP)).toEqual(v1);
    expect(slot.files.get(PRIMARY)).toEqual(current);
    expect(slot.events.indexOf(`close ${BACKUP}`)).toBeGreaterThan(-1);
    expect(slot.events.indexOf(`close ${BACKUP}`)).toBeLessThan(
      slot.events.indexOf(`writable ${PRIMARY}`),
    );
  });

  it('preserves an existing V1 recovery copy through later writes and clear', async () => {
    const slot = await workerSlot();
    const firstBackup = new Uint8Array([...v1, 77]);
    slot.files.set(BACKUP, firstBackup);
    expect(await slot.request('save')).toMatchObject({ ok: true });
    expect(await slot.request('save')).toMatchObject({ ok: true });
    expect(slot.files.get(BACKUP)).toEqual(firstBackup);
    expect(slot.events).not.toContain(`writable ${BACKUP}`);
    expect(await slot.request('clear')).toMatchObject({ ok: true });
    expect(slot.files.has(PRIMARY)).toBe(false);
    expect(slot.files.get(BACKUP)).toEqual(firstBackup);
    expect(await slot.request('load')).toMatchObject({ ok: true, bytes: null });
  });

  it('fails closed on an empty backup left by an interrupted creation', async () => {
    const slot = await workerSlot();
    slot.files.set(BACKUP, new Uint8Array());
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v1);
    expect(slot.files.get(BACKUP)).toEqual(new Uint8Array());
    expect(slot.events).not.toContain(`writable ${PRIMARY}`);
  });

  it.each([PRIMARY, BACKUP])('does not write when reading %s fails', async (name) => {
    const slot = await workerSlot();
    slot.files.set(BACKUP, v1.slice());
    slot.fail.file = name;
    slot.fail.phase = 'read';
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v1);
    expect(slot.events.filter((event) => event.startsWith('writable'))).toEqual([]);
  });

  it('retains the completed backup when the primary write fails', async () => {
    const slot = await workerSlot();
    slot.fail.file = PRIMARY;
    slot.fail.phase = 'write';
    expect(await slot.request('save')).toMatchObject({ ok: false });
    expect(slot.files.get(PRIMARY)).toEqual(v1);
    expect(slot.files.get(BACKUP)).toEqual(v1);
    expect(slot.events).toContain(`abort ${PRIMARY}`);
  });

  it.each([
    { previous: current, next: current },
    { previous: null, next: current },
  ])('writes the current schema without a historical backup when none is needed: %j', async ({ previous, next }) => {
    const slot = await workerSlot(previous);
    expect(await slot.request('save', next)).toMatchObject({ ok: true });
    expect(slot.files.get(PRIMARY)).toEqual(next);
    expect(slot.files.has(BACKUP)).toBe(false);
    expect(slot.files.has(V4_BACKUP)).toBe(false);
    expect(slot.files.has(V14_BACKUP)).toBe(false);
  });

  it.each([new Uint8Array([1, 0]), new Uint8Array([...v1.slice(0, 8), CURRENT_SAVE_VERSION + 1, 0, 77])])(
    'does not overwrite an unreadable or newer slot installed after this tab loaded', async (previous) => {
      const slot = await workerSlot(previous);
      expect(await slot.request('save')).toMatchObject({ ok: false });
      expect(slot.files.get(PRIMARY)).toEqual(previous);
      expect(slot.events).not.toContain(`writable ${PRIMARY}`);
    },
  );

  it('serializes simultaneous first saves from two worker instances under one origin lock', async () => {
    const slot = await workerSlot();
    const other = await slot.connect();
    const newer = new Uint8Array([...current, 42]);
    const responses = await Promise.all([slot.request('save'), other('save', newer)]);
    expect(responses.map((response) => response.ok)).toEqual([true, true]);
    expect(slot.files.get(PRIMARY)).toEqual(newer);
    expect(slot.files.get(BACKUP)).toEqual(v1);
    expect(slot.events.filter((event) => event === `writable ${BACKUP}`)).toHaveLength(1);
    expect(slot.locks.request).toHaveBeenCalledTimes(2);
    for (const [name] of slot.locks.request.mock.calls) expect(name).toBe('terrilives-save-slot');
  });

  it.each(['load', 'save', 'clear'] as const)('keeps bytes untouched when the %s lock fails', async (kind) => {
    const slot = await workerSlot();
    slot.locks.request.mockRejectedValue(new Error('lock denied'));
    expect(await slot.request(kind)).toMatchObject({ ok: false, error: 'lock denied' });
    expect(slot.events).toEqual([]);
    expect(slot.files.get(PRIMARY)).toEqual(v1);
  });

  it('reports unsupported Web Locks without touching storage', async () => {
    const slot = await workerSlot();
    vi.stubGlobal('navigator', {});
    expect(await slot.request('save')).toMatchObject({
      ok: false,
      error: 'Browser Web Locks are unavailable. Saved data has not been changed.',
    });
    expect(slot.events).toEqual([]);
    expect(slot.files.get(PRIMARY)).toEqual(v1);
  });
});
