/** Binary decoders for browser neighborhood and gathering views matching `crates/terri-wasm/src/browser_gatherings.rs`. */

const WIRE_VERSION = 1;
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });
const MIN_SAFE_I64 = BigInt(Number.MIN_SAFE_INTEGER);
const MAX_SAFE_I64 = BigInt(Number.MAX_SAFE_INTEGER);

export type GatheringPhase =
  | 'planned'
  | 'arriving'
  | 'active'
  | 'dinner_called'
  | 'wrapping_up'
  | 'ended';

export type GatheringGuestStatus =
  | 'invited'
  | 'declined'
  | 'en_route'
  | 'on_lot'
  | 'departed';

export type GatheringDeclineReason =
  | 'none'
  | 'work_shift_conflict'
  | 'card_cheat_distrust'
  | 'exhausted';

export interface GatheringNeighborOptionView {
  readonly simId: number;
  readonly name: string;
  readonly householdName: string;
  readonly homeLotName: string;
  readonly careerTitle: string;
  readonly shiftSummary: string;
  readonly workConflict: boolean;
  readonly distrustRefusal: boolean;
  readonly feelingWithHost: number;
  readonly metHousehold: boolean;
  readonly habitLabel: string | null;
  readonly habitDetail: string | null;
  readonly plusOneSimId: number | null;
  readonly plusOneName: string | null;
}

export interface GatheringPlannerView {
  readonly hostEntity: number;
  readonly hostSimId: number;
  readonly hostName: string;
  readonly startHour: number;
  readonly currentHour: number;
  readonly residentCount: number;
  readonly foodCostPerDinerCents: number;
  readonly householdFundsCents: number;
  readonly activeGathering: boolean;
  readonly neighbors: readonly GatheringNeighborOptionView[];
}

export interface UnmetResidentOption {
  readonly simId: number;
  readonly name: string;
}

export interface GatheringGuestView {
  readonly simId: number;
  readonly entity: number | null;
  readonly name: string;
  readonly homeLotName: string;
  readonly careerTitle: string;
  readonly plusOneOf: number | null;
  readonly status: GatheringGuestStatus;
  readonly declineReason: GatheringDeclineReason;
  readonly goalLabel: string;
  readonly habitLabel: string | null;
  readonly habitActed: boolean;
  readonly ateDinner: boolean;
  readonly unmetResidents: readonly UnmetResidentOption[];
}

export interface ActiveGatheringView {
  readonly id: bigint;
  readonly title: string;
  readonly hostSimId: number;
  readonly hostName: string;
  readonly phase: GatheringPhase;
  readonly startTick: bigint;
  readonly endTick: bigint;
  readonly foodCostCents: number;
  readonly dinnerCalled: boolean;
  readonly dinnersServed: number;
  readonly extraDinnersServed: number;
  readonly canCallDinner: boolean;
  readonly guests: readonly GatheringGuestView[];
  readonly activityNotes: readonly string[];
}

export interface NeighborhoodNeighborView {
  readonly simId: number;
  readonly name: string;
  readonly householdName: string;
  readonly homeLotName: string;
  readonly locationKind: 'visiting' | 'work' | 'park' | 'home';
  readonly locationLabel: string;
  readonly tier: string;
  readonly careerTitle: string;
  readonly shiftSummary: string;
  readonly habitLabel: string | null;
  readonly habitCount: number;
  readonly feelingWithSelected: number;
  readonly metByHousehold: boolean;
  readonly lastStorySummary: string;
  readonly onLotEntity: number | null;
}

export interface NeighborhoodOverview {
  readonly lotCount: number;
  readonly workplaceCount: number;
  readonly householdCount: number;
  readonly neighbors: readonly NeighborhoodNeighborView[];
}

class Reader {
  private offset = 0;
  private readonly view: DataView;

  constructor(private readonly bytes: Uint8Array) {
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  private need(count: number): void {
    if (this.offset + count > this.bytes.length) {
      throw new Error('Truncated gathering payload');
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
      throw new Error('Malformed gathering boolean');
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
      throw new Error('Gathering integer exceeds safe range');
    }
    return Number(v);
  }

  u64(): bigint {
    this.need(8);
    const v = this.view.getBigUint64(this.offset, true);
    this.offset += 8;
    return v;
  }

  f32(): number {
    this.need(4);
    const v = this.view.getFloat32(this.offset, true);
    this.offset += 4;
    if (!Number.isFinite(v)) {
      throw new Error('Malformed gathering float');
    }
    return v;
  }

  str(): string {
    const len = this.u32();
    this.need(len);
    const text = UTF8_DECODER.decode(this.bytes.subarray(this.offset, this.offset + len));
    this.offset += len;
    return text;
  }

  optU32(): number | null {
    return this.bool() ? this.u32() : null;
  }

  optStr(): string | null {
    return this.bool() ? this.str() : null;
  }

  assertEnd(): void {
    if (this.offset !== this.bytes.length) {
      throw new Error('Unexpected trailing bytes in gathering payload');
    }
  }
}

function decodePhase(code: number): GatheringPhase {
  switch (code) {
    case 0: return 'planned';
    case 1: return 'arriving';
    case 2: return 'active';
    case 3: return 'dinner_called';
    case 4: return 'wrapping_up';
    case 5: return 'ended';
    default: throw new Error(`Unknown gathering phase code: ${code}`);
  }
}

function decodeStatus(code: number): GatheringGuestStatus {
  switch (code) {
    case 0: return 'invited';
    case 1: return 'declined';
    case 2: return 'en_route';
    case 3: return 'on_lot';
    case 4: return 'departed';
    default: throw new Error(`Unknown gathering guest status code: ${code}`);
  }
}

function decodeDecline(code: number): GatheringDeclineReason {
  switch (code) {
    case 0: return 'none';
    case 1: return 'work_shift_conflict';
    case 2: return 'card_cheat_distrust';
    case 3: return 'exhausted';
    default: throw new Error(`Unknown gathering decline reason code: ${code}`);
  }
}

export function decodeGatheringPlanner(bytes: Uint8Array): GatheringPlannerView | null {
  if (bytes.length === 0) return null;
  const r = new Reader(bytes);
  if (r.u8() !== WIRE_VERSION) throw new Error('Unsupported gathering wire version');
  const hostEntity = r.u32();
  const hostSimId = r.u32();
  const hostName = r.str();
  const startHour = r.u32();
  const currentHour = r.u32();
  const residentCount = r.u32();
  const foodCostPerDinerCents = r.i64Number();
  const householdFundsCents = r.i64Number();
  const activeGathering = r.bool();
  const count = r.u32();
  const neighbors: GatheringNeighborOptionView[] = [];
  for (let i = 0; i < count; i += 1) {
    neighbors.push({
      simId: r.u32(),
      name: r.str(),
      householdName: r.str(),
      homeLotName: r.str(),
      careerTitle: r.str(),
      shiftSummary: r.str(),
      workConflict: r.bool(),
      distrustRefusal: r.bool(),
      feelingWithHost: r.f32(),
      metHousehold: r.bool(),
      habitLabel: r.optStr(),
      habitDetail: r.optStr(),
      plusOneSimId: r.optU32(),
      plusOneName: r.optStr(),
    });
  }
  r.assertEnd();
  return {
    hostEntity,
    hostSimId,
    hostName,
    startHour,
    currentHour,
    residentCount,
    foodCostPerDinerCents,
    householdFundsCents,
    activeGathering,
    neighbors,
  };
}

export function decodeActiveGathering(bytes: Uint8Array): ActiveGatheringView | null {
  if (bytes.length === 0) return null;
  const r = new Reader(bytes);
  if (r.u8() !== WIRE_VERSION) throw new Error('Unsupported gathering wire version');
  const id = r.u64();
  const title = r.str();
  const hostSimId = r.u32();
  const hostName = r.str();
  const phase = decodePhase(r.u8());
  const startTick = r.u64();
  const endTick = r.u64();
  const foodCostCents = r.i64Number();
  const dinnerCalled = r.bool();
  const dinnersServed = r.u16();
  const extraDinnersServed = r.u16();
  const canCallDinner = r.bool();
  const guestCount = r.u32();
  const guests: GatheringGuestView[] = [];
  for (let i = 0; i < guestCount; i += 1) {
    const simId = r.u32();
    const entity = r.optU32();
    const name = r.str();
    const homeLotName = r.str();
    const careerTitle = r.str();
    const plusOneOf = r.optU32();
    const status = decodeStatus(r.u8());
    const declineReason = decodeDecline(r.u8());
    const goalLabel = r.str();
    const habitLabel = r.optStr();
    const habitActed = r.bool();
    const ateDinner = r.bool();
    const unmetCount = r.u32();
    const unmetResidents: UnmetResidentOption[] = [];
    for (let k = 0; k < unmetCount; k += 1) {
      unmetResidents.push({ simId: r.u32(), name: r.str() });
    }
    guests.push({
      simId,
      entity,
      name,
      homeLotName,
      careerTitle,
      plusOneOf,
      status,
      declineReason,
      goalLabel,
      habitLabel,
      habitActed,
      ateDinner,
      unmetResidents,
    });
  }
  const noteCount = r.u32();
  const activityNotes: string[] = [];
  for (let i = 0; i < noteCount; i += 1) {
    activityNotes.push(r.str());
  }
  r.assertEnd();
  return {
    id,
    title,
    hostSimId,
    hostName,
    phase,
    startTick,
    endTick,
    foodCostCents,
    dinnerCalled,
    dinnersServed,
    extraDinnersServed,
    canCallDinner,
    guests,
    activityNotes,
  };
}

export function decodeNeighborhoodOverview(bytes: Uint8Array): NeighborhoodOverview | null {
  if (bytes.length === 0) return null;
  const r = new Reader(bytes);
  if (r.u8() !== WIRE_VERSION) throw new Error('Unsupported gathering wire version');
  const lotCount = r.u32();
  const workplaceCount = r.u32();
  const householdCount = r.u32();
  const count = r.u32();
  const neighbors: NeighborhoodNeighborView[] = [];
  for (let i = 0; i < count; i += 1) {
    const simId = r.u32();
    const name = r.str();
    const householdName = r.str();
    const homeLotName = r.str();
    const rawKind = r.str();
    if (rawKind !== 'visiting' && rawKind !== 'work' && rawKind !== 'park' && rawKind !== 'home') {
      throw new Error(`Unknown gathering location kind: ${rawKind}`);
    }
    const locationKind = rawKind;
    const locationLabel = r.str();
    const tier = r.str();
    const careerTitle = r.str();
    const shiftSummary = r.str();
    const habitLabel = r.optStr();
    const habitCount = r.u16();
    const feelingWithSelected = r.f32();
    const metByHousehold = r.bool();
    const lastStorySummary = r.str();
    const onLotEntity = r.optU32();
    neighbors.push({
      simId,
      name,
      householdName,
      homeLotName,
      locationKind,
      locationLabel,
      tier,
      careerTitle,
      shiftSummary,
      habitLabel,
      habitCount,
      feelingWithSelected,
      metByHousehold,
      lastStorySummary,
      onLotEntity,
    });
  }
  r.assertEnd();
  return { lotCount, workplaceCount, householdCount, neighbors };
}
