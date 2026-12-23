import { expect, test } from 'vitest';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { buildDoorThunk } from '../../scripts/build-door-thunk.mjs';

const source = readFileSync(new URL('../public/audio/doors/close.wav', import.meta.url));
const output = readFileSync(new URL('../public/audio/doors/close-thunk.wav', import.meta.url));

function signal(bytes, frames) {
  let peak = 0, energy = 0, highEnergy = 0, high = 0, previous = 0;
  const decay = Math.exp(-2 * Math.PI * 2500 / 48000);
  for (let frame = 0; frame < frames; frame++) {
    const value = bytes.readInt16LE(44 + frame * 4) / 32768;
    high = decay * (high + value - previous);
    previous = value;
    peak = Math.max(peak, Math.abs(value));
    energy += value * value;
    highEnergy += high * high;
  }
  return {peak, energy, highEnergy};
}

test('closing thunk contains a shorter nonzero impact with reduced sharp energy', () => {
  expect(output.toString('ascii', 0, 4)).toBe('RIFF');
  expect(output.readUInt16LE(22)).toBe(2);
  expect(output.readUInt32LE(24)).toBe(48000);
  expect(output.readUInt16LE(34)).toBe(16);
  expect(output.readUInt32LE(40)).toBe(15360 * 4);
  expect(output.length).toBe(44 + 15360 * 4);
  const original = signal(source, 15360);
  const thunk = signal(output, 15360);
  const regenerated = signal(buildDoorThunk(source), 15360);
  expect(thunk.peak).toBeGreaterThan(0.1);
  expect(thunk.peak).toBeLessThan(original.peak * 0.6);
  expect(thunk.energy).toBeGreaterThan(original.energy * 0.3);
  expect(thunk.highEnergy).toBeLessThan(original.highEnergy * 0.02);
  expect(regenerated.highEnergy).toBeLessThan(original.highEnergy * 0.02);
  for (const channel of [0, 1]) {
    expect(output.readInt16LE(44 + channel * 2)).toBe(0);
    expect(output.readInt16LE(44 + 15359 * 4 + channel * 2)).toBe(0);
  }
});

test('closing thunk rebuilds exactly from the preserved source', () => {
  expect(buildDoorThunk(source).equals(output)).toBe(true);
  expect(createHash('sha256').update(output).digest('hex')).toBe(
    '3df7b05fe5101da61d0f06e523b52f0f038bee32c22fca2569107bf58f087cc3');
});

test('closing thunk preparation rejects a changed source', () => {
  const changed = Buffer.from(source);
  changed[100] ^= 1;
  expect(() => buildDoorThunk(changed)).toThrow('Door source hash mismatch');
});

test('closing thunk rejects non-byte inputs, truncated buffers, non-16 fmt chunks, and undersized data chunks', () => {
  expect(() => buildDoorThunk('not bytes')).toThrow(/Buffer or Uint8Array/);
  expect(() => buildDoorThunk(Buffer.alloc(10))).toThrow(/Expected stereo PCM16/);

  const badFmt = Buffer.from(source);
  badFmt.writeUInt32LE(18, 16);
  expect(() => buildDoorThunk(badFmt)).toThrow(/Expected stereo PCM16/);

  const shortData = Buffer.from(source);
  shortData.writeUInt32LE(100, 40);
  expect(() => buildDoorThunk(shortData)).toThrow(/Expected stereo PCM16/);

  const view = new Uint8Array(source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength));
  expect(buildDoorThunk(view).equals(output)).toBe(true);
});

test('closing thunk CLI creates output, accepts identical reruns, and refuses overwriting changed bytes', () => {
  const root = mkdtempSync(join(tmpdir(), 'terrilives-door-thunk-'));
  try {
    mkdirSync(join(root, 'scripts'));
    mkdirSync(join(root, 'web/proofs'), { recursive: true });
    mkdirSync(join(root, 'web/public/audio/doors'), { recursive: true });
    const script = join(root, 'scripts/build-door-thunk.mjs');
    const destination = join(root, 'web/public/audio/doors/close-thunk.wav');
    copyFileSync(new URL('../../scripts/build-door-thunk.mjs', import.meta.url), script);
    copyFileSync(new URL('../proofs/prepare-water-loop.js', import.meta.url), join(root, 'web/proofs/prepare-water-loop.js'));
    copyFileSync(new URL('../public/audio/doors/close.wav', import.meta.url), join(root, 'web/public/audio/doors/close.wav'));
    writeFileSync(join(root, 'package.json'), '{"type":"module"}');

    const run = () => spawnSync(process.execPath, [script], { encoding: 'utf8', windowsHide: true, timeout: 5_000 });
    expect(run().status).toBe(0);
    expect(readFileSync(destination).equals(output)).toBe(true);
    expect(run().status).toBe(0);

    const changed = Buffer.from('keep this distinct file');
    writeFileSync(destination, changed);
    const conflict = run();
    expect(conflict.status).toBe(1);
    expect(conflict.stderr).toContain('refusing overwrite');
    expect(readFileSync(destination).equals(changed)).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
