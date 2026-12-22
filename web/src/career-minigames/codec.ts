/** Binary decoders for career shift minigame views matching `crates/terri-wasm/src/browser_career_minigames.rs`. */

const WIRE_VERSION = 1;
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });
const MIN_SAFE_I64 = BigInt(Number.MIN_SAFE_INTEGER);
const MAX_SAFE_I64 = BigInt(Number.MAX_SAFE_INTEGER);

export interface ActiveCareerOfferView {
  readonly offerId: bigint;
  readonly entity: number;
  readonly sim: number;
  readonly simName: string;
  readonly career: number;
  readonly jobId: string;
  readonly jobTitle: string;
  readonly pathLabel: string;
  readonly minigameId: string;
  readonly title: string;
  readonly ctaLabel: string;
  readonly headline: string;
  readonly subtext: string;
  readonly seed: bigint;
  readonly maxSteps: number;
  readonly maxBonusCents: number;
  readonly offeredAtTick: bigint;
  readonly shiftStartTick: bigint;
  readonly shiftEndTick: bigint;
}

export interface CareerSettlementView {
  readonly offerId: bigint;
  readonly sim: number;
  readonly career: number;
  readonly jobTitle: string;
  readonly minigameTitle: string;
  readonly bonusCents: number;
  readonly score: number;
  readonly maxScore: number;
  readonly shiftStartTick: bigint;
  readonly settledTick: bigint;
}

export interface CareerMinigameSummaryView {
  readonly offersEnabled: boolean;
  readonly hasActiveOfferForSim: boolean;
  readonly activeOfferId: bigint | null;
  readonly activeMinigameId: string | null;
  readonly activeMinigameTitle: string | null;
  readonly activeCtaLabel: string | null;
  readonly activeMaxBonusCents: number | null;
  readonly latestSettlement: CareerSettlementView | null;
}

class Reader {
  private offset = 0;
  private readonly view: DataView;

  constructor(private readonly bytes: Uint8Array) {
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  private need(count: number): void {
    if (this.offset + count > this.bytes.length) {
      throw new Error('Truncated career minigame payload');
    }
  }

  u8(): number {
    this.need(1);
    const v = this.view.getUint8(this.offset);
    this.offset += 1;
    return v;
  }

  bool(): boolean {
    const v = this.u8();
    if (v !== 0 && v !== 1) {
      throw new Error('Malformed career minigame boolean');
    }
    return v === 1;
  }

  u16(): number {
    this.need(2);
    const v = this.view.getUint16(this.offset, true);
    this.offset += 2;
    return v;
  }

  u32(): number {
    this.need(4);
    const v = this.view.getUint32(this.offset, true);
    this.offset += 4;
    return v;
  }

  i64Number(): number {
    this.need(8);
    const v = this.view.getBigInt64(this.offset, true);
    this.offset += 8;
    if (v < MIN_SAFE_I64 || v > MAX_SAFE_I64) {
      throw new Error('Career minigame integer exceeds safe range');
    }
    return Number(v);
  }

  u64(): bigint {
    this.need(8);
    const v = this.view.getBigUint64(this.offset, true);
    this.offset += 8;
    return v;
  }

  str(): string {
    const len = this.u32();
    this.need(len);
    const text = UTF8_DECODER.decode(this.bytes.subarray(this.offset, this.offset + len));
    this.offset += len;
    return text;
  }

  optU64(): bigint | null {
    return this.bool() ? this.u64() : null;
  }

  optI64Number(): number | null {
    return this.bool() ? this.i64Number() : null;
  }

  optStr(): string | null {
    return this.bool() ? this.str() : null;
  }

  assertEnd(): void {
    if (this.offset !== this.bytes.length) {
      throw new Error('Unexpected trailing bytes in career minigame payload');
    }
  }
}

export function decodeActiveCareerOffer(bytes: Uint8Array): ActiveCareerOfferView | null {
  if (bytes.length === 0) return null;
  const r = new Reader(bytes);
  if (r.u8() !== WIRE_VERSION) throw new Error('Unsupported career minigame wire version');
  const view: ActiveCareerOfferView = {
    offerId: r.u64(),
    entity: r.u32(),
    sim: r.u32(),
    simName: r.str(),
    career: r.u32(),
    jobId: r.str(),
    jobTitle: r.str(),
    pathLabel: r.str(),
    minigameId: r.str(),
    title: r.str(),
    ctaLabel: r.str(),
    headline: r.str(),
    subtext: r.str(),
    seed: r.u64(),
    maxSteps: r.u16(),
    maxBonusCents: r.i64Number(),
    offeredAtTick: r.u64(),
    shiftStartTick: r.u64(),
    shiftEndTick: r.u64(),
  };
  r.assertEnd();
  return view;
}

export function decodeCareerMinigameSummary(bytes: Uint8Array): CareerMinigameSummaryView | null {
  if (bytes.length === 0) return null;
  const r = new Reader(bytes);
  if (r.u8() !== WIRE_VERSION) throw new Error('Unsupported career minigame wire version');
  const offersEnabled = r.bool();
  const hasActiveOfferForSim = r.bool();
  const activeOfferId = r.optU64();
  const activeMinigameId = r.optStr();
  const activeMinigameTitle = r.optStr();
  const activeCtaLabel = r.optStr();
  const activeMaxBonusCents = r.optI64Number();
  let latestSettlement: CareerSettlementView | null = null;
  if (r.bool()) {
    latestSettlement = {
      offerId: r.u64(),
      sim: r.u32(),
      career: r.u32(),
      jobTitle: r.str(),
      minigameTitle: r.str(),
      bonusCents: r.i64Number(),
      score: r.u16(),
      maxScore: r.u16(),
      shiftStartTick: r.u64(),
      settledTick: r.u64(),
    };
  }
  r.assertEnd();
  return {
    offersEnabled,
    hasActiveOfferForSim,
    activeOfferId,
    activeMinigameId,
    activeMinigameTitle,
    activeCtaLabel,
    activeMaxBonusCents,
    latestSettlement,
  };
}
