import { describe, expect, it } from 'vitest';
import {
  decodeActiveCardGames,
  decodeCardGameSession,
  decodeCardGameSetup,
} from '../src/card-games/codec.js';

class Writer {
  private readonly chunks: number[] = [];

  u8(v: number): void {
    this.chunks.push(v & 0xff);
  }

  u16(v: number): void {
    const b = new ArrayBuffer(2);
    new DataView(b).setUint16(0, v, true);
    this.chunks.push(...new Uint8Array(b));
  }

  u32(v: number): void {
    const b = new ArrayBuffer(4);
    new DataView(b).setUint32(0, v, true);
    this.chunks.push(...new Uint8Array(b));
  }

  i32(v: number): void {
    const b = new ArrayBuffer(4);
    new DataView(b).setInt32(0, v, true);
    this.chunks.push(...new Uint8Array(b));
  }

  u64(v: bigint): void {
    const b = new ArrayBuffer(8);
    new DataView(b).setBigUint64(0, v, true);
    this.chunks.push(...new Uint8Array(b));
  }

  f32(v: number): void {
    const b = new ArrayBuffer(4);
    new DataView(b).setFloat32(0, v, true);
    this.chunks.push(...new Uint8Array(b));
  }

  str(s: string): void {
    const encoded = new TextEncoder().encode(s);
    this.u32(encoded.length);
    this.chunks.push(...encoded);
  }

  bytes(): Uint8Array {
    return new Uint8Array(this.chunks);
  }
}

describe('card game binary codec', () => {
  it('returns null or empty list for empty buffers', () => {
    expect(decodeCardGameSetup(new Uint8Array())).toBeNull();
    expect(decodeCardGameSession(new Uint8Array())).toBeNull();
    expect(decodeActiveCardGames(new Uint8Array())).toEqual([]);
  });

  it('decodes setup view with shift timings and refused-cheat reason', () => {
    const w = new Writer();
    w.u8(1); // WIRE_VERSION
    w.u32(12); // table
    w.u32(2); // host entity
    w.u32(0); // host simId
    w.u8(3); // freeChairs
    w.u8(3); // durations len
    w.u16(60);
    w.u16(120);
    w.u16(180);
    w.u32(2); // companions len
    // Companion 1: available, shift at 1140
    w.u32(1);
    w.u32(5);
    w.str('Bill');
    w.u8(62);
    w.u8(1);
    w.u64(1140n);
    w.u8(1);
    w.u8(0);
    // Companion 2: refused cheat (palmed card = 2)
    w.u32(2);
    w.u32(6);
    w.str('Casey');
    w.u8(4);
    w.u8(0);
    w.u8(0);
    w.u8(1);
    w.u8(6);
    w.u32(2);
    w.u32(0);
    w.u8(2);
    // hostReason = None
    w.u8(0);

    const decoded = decodeCardGameSetup(w.bytes());
    expect(decoded).toEqual({
      table: 12,
      host: 2,
      hostSimId: 0,
      freeChairs: 3,
      validDurations: [60, 120, 180],
      companions: [
        { simId: 1, entity: 5, name: 'Bill', honesty: 62, nextShiftTick: 1140, available: true, reason: null },
        {
          simId: 2,
          entity: 6,
          name: 'Casey',
          honesty: 4,
          nextShiftTick: null,
          available: false,
          reason: { kind: 'refused-cheat', witness: 2, cheater: 0, method: 'palmed-card' },
        },
      ],
      hostReason: null,
    });
  });

  it('decodes live session and caught-cheating payload accurately', () => {
    const w = new Writer();
    w.u8(1); // WIRE_VERSION
    w.u64(42n);
    w.u32(12);
    w.u32(0);
    w.u8(1); // playing
    w.u64(700n);
    w.u64(820n);
    w.u16(40);
    w.u16(120);
    w.u16(2);
    w.u16(10);
    w.u16(30);
    w.u32(1);
    w.u32(2);
    w.u8(1);
    w.u32(0);
    w.u8(1); // autonomous
    w.u32(2); // participants
    w.u32(0); w.u32(2); w.str('Tim'); w.u32(14); w.u8(1); w.u8(5); w.u16(2); i32Write(w, 25);
    w.u32(1); w.u32(5); w.str('Bill'); w.u32(15); w.u8(1); w.u8(88); w.u16(0); i32Write(w, 25);
    // lastReaction: HandWon
    w.u8(1); w.u32(0); w.u32(1); w.u8(0); w.u64(790n);
    // resolvedCheat: None
    w.u8(0);

    const decoded = decodeCardGameSession(w.bytes());
    expect(decoded).not.toBeNull();
    expect(decoded!.sessionId).toBe(42n);
    expect(decoded!.autonomous).toBe(true);
    expect(decoded!.participants[0].name).toBe('Tim');
    expect(decoded!.lastReaction).toEqual({ speakerSimId: 0, targetSimId: 1, kind: 'hand-won', tick: 790 });
  });

  it('rejects truncated payloads and unsupported wire versions', () => {
    expect(() => decodeCardGameSetup(new Uint8Array([2, 0]))).toThrow();
    expect(() => decodeCardGameSession(new Uint8Array([1, 0, 0]))).toThrow();
    expect(() => decodeActiveCardGames(new Uint8Array([1, 1, 0, 0, 0]))).toThrow();
  });
});

function i32Write(w: Writer, value: number): void {
  w.i32(value);
}
