import { describe, expect, it } from 'vitest';
import {
  decodeActiveCareerOffer,
  decodeCareerMinigameSummary,
} from '../src/career-minigames/codec.js';

class TestWriter {
  private readonly chunks: number[] = [1];

  bool(v: boolean): void {
    this.chunks.push(v ? 1 : 0);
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

  i64(v: number): void {
    const b = new ArrayBuffer(8);
    new DataView(b).setBigInt64(0, BigInt(v), true);
    this.chunks.push(...new Uint8Array(b));
  }

  u64(v: bigint): void {
    const b = new ArrayBuffer(8);
    new DataView(b).setBigUint64(0, v, true);
    this.chunks.push(...new Uint8Array(b));
  }

  str(s: string): void {
    const encoded = new TextEncoder().encode(s);
    this.u32(encoded.length);
    this.chunks.push(...encoded);
  }

  optU64(v: bigint | null): void {
    if (v === null) {
      this.bool(false);
    } else {
      this.bool(true);
      this.u64(v);
    }
  }

  optI64(v: number | null): void {
    if (v === null) {
      this.bool(false);
    } else {
      this.bool(true);
      this.i64(v);
    }
  }

  optStr(v: string | null): void {
    if (v === null) {
      this.bool(false);
    } else {
      this.bool(true);
      this.str(v);
    }
  }

  finish(): Uint8Array {
    return new Uint8Array(this.chunks);
  }
}

describe('career minigames binary codec', () => {
  it('returns null for empty offer and summary payloads', () => {
    expect(decodeActiveCareerOffer(new Uint8Array())).toBeNull();
    expect(decodeCareerMinigameSummary(new Uint8Array())).toBeNull();
  });

  it('decodes active career offers including 64-bit offer and seed fields', () => {
    const w = new TestWriter();
    const offerId = 0x1234_5678_9abc_def0n;
    const seed = 0xfedc_ba98_7654_3210n;
    w.u64(offerId);
    w.u32(4);
    w.u32(1);
    w.str('Bill');
    w.u32(8);
    w.str('night_watch_guard');
    w.str('Night watch');
    w.str('Night watch');
    w.str('night_watch_cameras');
    w.str('Night watch');
    w.str('Check cameras');
    w.str('Something changed at work');
    w.str('Spot the change for up to $15 extra.');
    w.u64(seed);
    w.u16(3);
    w.i64(1500);
    w.u64(460n);
    w.u64(360n);
    w.u64(840n);
    const bytes = w.finish();

    const decoded = decodeActiveCareerOffer(bytes);
    expect(decoded).toEqual({
      offerId,
      entity: 4,
      sim: 1,
      simName: 'Bill',
      career: 8,
      jobId: 'night_watch_guard',
      jobTitle: 'Night watch',
      pathLabel: 'Night watch',
      minigameId: 'night_watch_cameras',
      title: 'Night watch',
      ctaLabel: 'Check cameras',
      headline: 'Something changed at work',
      subtext: 'Spot the change for up to $15 extra.',
      seed,
      maxSteps: 3,
      maxBonusCents: 1500,
      offeredAtTick: 460n,
      shiftStartTick: 360n,
      shiftEndTick: 840n,
    });

    const truncated = bytes.subarray(0, bytes.length - 1);
    expect(() => decodeActiveCareerOffer(truncated)).toThrow(/Truncated/);

    const wrongVersion = new Uint8Array(bytes);
    wrongVersion[0] = 99;
    expect(() => decodeActiveCareerOffer(wrongVersion)).toThrow(/wire version/);

    const trailing = new Uint8Array([...bytes, 0]);
    expect(() => decodeActiveCareerOffer(trailing)).toThrow(/trailing bytes/);
  });

  it('decodes summaries both with and without latest settlements', () => {
    const emptySettlement = new TestWriter();
    emptySettlement.bool(true);
    emptySettlement.bool(false);
    emptySettlement.optU64(null);
    emptySettlement.optStr(null);
    emptySettlement.optStr(null);
    emptySettlement.optStr(null);
    emptySettlement.optI64(null);
    emptySettlement.bool(false);

    expect(decodeCareerMinigameSummary(emptySettlement.finish())).toEqual({
      offersEnabled: true,
      hasActiveOfferForSim: false,
      activeOfferId: null,
      activeMinigameId: null,
      activeMinigameTitle: null,
      activeCtaLabel: null,
      activeMaxBonusCents: null,
      latestSettlement: null,
    });

    const withSettlement = new TestWriter();
    withSettlement.bool(false);
    withSettlement.bool(true);
    withSettlement.optU64(42n);
    withSettlement.optStr('reply_all');
    withSettlement.optStr('Reply All');
    withSettlement.optStr('Route invitation');
    withSettlement.optI64(1500);
    withSettlement.bool(true);
    withSettlement.u64(41n);
    withSettlement.u32(0);
    withSettlement.u32(0);
    withSettlement.str('Office clerk');
    withSettlement.str('Reply All');
    withSettlement.i64(1000);
    withSettlement.u16(2);
    withSettlement.u16(3);
    withSettlement.u64(360n);
    withSettlement.u64(510n);
    const payload = withSettlement.finish();

    expect(decodeCareerMinigameSummary(payload)).toEqual({
      offersEnabled: false,
      hasActiveOfferForSim: true,
      activeOfferId: 42n,
      activeMinigameId: 'reply_all',
      activeMinigameTitle: 'Reply All',
      activeCtaLabel: 'Route invitation',
      activeMaxBonusCents: 1500,
      latestSettlement: {
        offerId: 41n,
        sim: 0,
        career: 0,
        jobTitle: 'Office clerk',
        minigameTitle: 'Reply All',
        bonusCents: 1000,
        score: 2,
        maxScore: 3,
        shiftStartTick: 360n,
        settledTick: 510n,
      },
    });

    expect(() => decodeCareerMinigameSummary(payload.subarray(0, payload.length - 2))).toThrow(
      /Truncated/,
    );
  });

  it('rejects non-boolean flags, unsafe i64 integers, and invalid UTF-8 bytes', () => {
    const badBool = new TestWriter();
    badBool.bool(true);
    const badBoolBytes = badBool.finish();
    badBoolBytes[1] = 2;
    expect(() => decodeCareerMinigameSummary(badBoolBytes)).toThrow(/boolean/i);

    const badInt = new TestWriter();
    badInt.bool(true);
    badInt.bool(false);
    badInt.optU64(null);
    badInt.optStr(null);
    badInt.optStr(null);
    badInt.optStr(null);
    badInt.bool(true);
    const big = new ArrayBuffer(8);
    new DataView(big).setBigInt64(0, BigInt(Number.MAX_SAFE_INTEGER) + 2n, true);
    const badIntBytes = new Uint8Array([...badInt.finish(), ...new Uint8Array(big), 0]);
    expect(() => decodeCareerMinigameSummary(badIntBytes)).toThrow(/safe range/i);

    const badUtf8 = new TestWriter();
    badUtf8.bool(true);
    badUtf8.bool(false);
    badUtf8.optU64(null);
    badUtf8.bool(true);
    badUtf8.u32(1);
    const badUtf8Bytes = new Uint8Array([...badUtf8.finish(), 0xff, 0, 0, 0, 0]);
    expect(() => decodeCareerMinigameSummary(badUtf8Bytes)).toThrow();
  });
});
