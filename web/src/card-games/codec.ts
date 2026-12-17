/** Binary decoders for browser card-game state matching `crates/terri-wasm/src/browser_card_games.rs`. */

const WIRE_VERSION = 1;
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });
const MAX_SAFE_U64 = BigInt(Number.MAX_SAFE_INTEGER);

export type CheatMethod = 'extra-card-in-sleeve' | 'marked-card' | 'palmed-card';
export type CardReactionKind = 'hand-won' | 'close-call' | 'caught-cheating';
export type CardPhase = 'gathering' | 'playing';

export type CardDeclineReason =
  | { readonly kind: 'at-work' }
  | { readonly kind: 'shift-too-soon'; readonly nextShiftTick: number }
  | { readonly kind: 'already-playing' }
  | { readonly kind: 'asleep' }
  | { readonly kind: 'urgent-need' }
  | { readonly kind: 'busy' }
  | { readonly kind: 'refused-cheat'; readonly witness: number; readonly cheater: number; readonly method: CheatMethod }
  | { readonly kind: 'no-seat' }
  | { readonly kind: 'table-busy' }
  | { readonly kind: 'invalid-duration' }
  | { readonly kind: 'invalid-count' };

export interface CardCompanionOption {
  readonly simId: number;
  readonly entity: number;
  readonly name: string;
  readonly honesty: number;
  readonly nextShiftTick: number | null;
  readonly available: boolean;
  readonly reason: CardDeclineReason | null;
}

export interface CardGameSetupView {
  readonly table: number;
  readonly host: number;
  readonly hostSimId: number;
  readonly freeChairs: number;
  readonly validDurations: readonly number[];
  readonly companions: readonly CardCompanionOption[];
  readonly hostReason: CardDeclineReason | null;
}

export interface CardParticipantView {
  readonly simId: number;
  readonly entity: number;
  readonly name: string;
  readonly chair: number;
  readonly seated: boolean;
  readonly honesty: number;
  readonly handsWon: number;
  readonly friendshipGainedMilli: number;
}

export interface CardWitnessView {
  readonly simId: number;
  readonly entity: number;
  readonly name: string;
  readonly beforeFeeling: number;
  readonly afterFeeling: number;
}

export interface CardCheatView {
  readonly handNumber: number;
  readonly tick: number;
  readonly cheaterSimId: number;
  readonly cheaterName: string;
  readonly method: CheatMethod;
  readonly witnesses: readonly CardWitnessView[];
  readonly missed: readonly { readonly simId: number; readonly name: string }[];
}

export interface CardReactionView {
  readonly speakerSimId: number;
  readonly targetSimId: number;
  readonly kind: CardReactionKind;
  readonly tick: number;
}

export interface CardGameSessionView {
  readonly sessionId: bigint;
  readonly table: number;
  readonly hostSimId: number;
  readonly phase: CardPhase;
  readonly startTick: number;
  readonly endTick: number;
  readonly remainingTicks: number;
  readonly plannedDuration: number;
  readonly handNumber: number;
  readonly handProgressTicks: number;
  readonly handTotalTicks: number;
  readonly dealerSimId: number;
  readonly nextTurnSimId: number;
  readonly lastWinnerSimId: number | null;
  readonly autonomous: boolean;
  readonly participants: readonly CardParticipantView[];
  readonly lastReaction: CardReactionView | null;
  readonly resolvedCheat: CardCheatView | null;
}

function fail(message = 'Malformed native card game payload.'): never {
  throw new Error(message);
}

class Reader {
  private readonly view: DataView;
  private offset = 0;

  constructor(private readonly bytes: Uint8Array) {
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  private need(count: number): void {
    if (this.offset + count > this.bytes.byteLength) fail('Truncated card game payload.');
  }

  u8(): number {
    this.need(1);
    return this.bytes[this.offset++];
  }

  bool(): boolean {
    const value = this.u8();
    if (value !== 0 && value !== 1) fail();
    return value === 1;
  }

  u16(): number {
    this.need(2);
    const value = this.view.getUint16(this.offset, true);
    this.offset += 2;
    return value;
  }

  u32(): number {
    this.need(4);
    const value = this.view.getUint32(this.offset, true);
    this.offset += 4;
    return value;
  }

  i32(): number {
    this.need(4);
    const value = this.view.getInt32(this.offset, true);
    this.offset += 4;
    return value;
  }

  u64BigInt(): bigint {
    this.need(8);
    const value = this.view.getBigUint64(this.offset, true);
    this.offset += 8;
    return value;
  }

  u64Number(): number {
    const value = this.u64BigInt();
    if (value > MAX_SAFE_U64) fail('Card game tick exceeds safe integer range.');
    return Number(value);
  }

  f32(): number {
    this.need(4);
    const value = this.view.getFloat32(this.offset, true);
    this.offset += 4;
    if (!Number.isFinite(value)) fail();
    return value;
  }

  text(): string {
    const length = this.u32();
    this.need(length);
    const slice = this.bytes.subarray(this.offset, this.offset + length);
    this.offset += length;
    return UTF8_DECODER.decode(slice);
  }

  done(): void {
    if (this.offset !== this.bytes.byteLength) fail('Trailing bytes in card game payload.');
  }
}

const CHEAT_METHODS: readonly CheatMethod[] = ['extra-card-in-sleeve', 'marked-card', 'palmed-card'];
const REACTION_KINDS: readonly CardReactionKind[] = ['hand-won', 'close-call', 'caught-cheating'];

function readCheatMethod(reader: Reader): CheatMethod {
  const code = reader.u8();
  const method = CHEAT_METHODS[code];
  if (!method) fail();
  return method;
}

function readReactionKind(reader: Reader): CardReactionKind {
  const code = reader.u8();
  const kind = REACTION_KINDS[code];
  if (!kind) fail();
  return kind;
}

function readReason(reader: Reader): CardDeclineReason | null {
  const present = reader.bool();
  if (!present) return null;
  const tag = reader.u8();
  switch (tag) {
    case 0: return { kind: 'at-work' };
    case 1: return { kind: 'shift-too-soon', nextShiftTick: reader.u64Number() };
    case 2: return { kind: 'already-playing' };
    case 3: return { kind: 'asleep' };
    case 4: return { kind: 'urgent-need' };
    case 5: return { kind: 'busy' };
    case 6: return {
      kind: 'refused-cheat',
      witness: reader.u32(),
      cheater: reader.u32(),
      method: readCheatMethod(reader),
    };
    case 7: return { kind: 'no-seat' };
    case 8: return { kind: 'table-busy' };
    case 9: return { kind: 'invalid-duration' };
    case 10: return { kind: 'invalid-count' };
    default: fail();
  }
}

function readCompanion(reader: Reader): CardCompanionOption {
  const simId = reader.u32();
  const entity = reader.u32();
  const name = reader.text();
  const honesty = reader.u8();
  const nextShiftTick = reader.bool() ? reader.u64Number() : null;
  const available = reader.bool();
  const reason = readReason(reader);
  return { simId, entity, name, honesty, nextShiftTick, available, reason };
}

function readParticipant(reader: Reader): CardParticipantView {
  return {
    simId: reader.u32(),
    entity: reader.u32(),
    name: reader.text(),
    chair: reader.u32(),
    seated: reader.bool(),
    honesty: reader.u8(),
    handsWon: reader.u16(),
    friendshipGainedMilli: reader.i32(),
  };
}

function readReaction(reader: Reader): CardReactionView {
  return {
    speakerSimId: reader.u32(),
    targetSimId: reader.u32(),
    kind: readReactionKind(reader),
    tick: reader.u64Number(),
  };
}

function readWitness(reader: Reader): CardWitnessView {
  return {
    simId: reader.u32(),
    entity: reader.u32(),
    name: reader.text(),
    beforeFeeling: reader.f32(),
    afterFeeling: reader.f32(),
  };
}

function readCheat(reader: Reader): CardCheatView {
  const handNumber = reader.u16();
  const tick = reader.u64Number();
  const cheaterSimId = reader.u32();
  const cheaterName = reader.text();
  const method = readCheatMethod(reader);
  const witnessCount = reader.u32();
  const witnesses: CardWitnessView[] = [];
  for (let i = 0; i < witnessCount; i++) witnesses.push(readWitness(reader));
  const missedCount = reader.u32();
  const missed: { readonly simId: number; readonly name: string }[] = [];
  for (let i = 0; i < missedCount; i++) missed.push({ simId: reader.u32(), name: reader.text() });
  return { handNumber, tick, cheaterSimId, cheaterName, method, witnesses, missed };
}

function readSession(reader: Reader): CardGameSessionView {
  const sessionId = reader.u64BigInt();
  const table = reader.u32();
  const hostSimId = reader.u32();
  const phaseCode = reader.u8();
  if (phaseCode !== 0 && phaseCode !== 1) fail();
  const phase: CardPhase = phaseCode === 0 ? 'gathering' : 'playing';
  const startTick = reader.u64Number();
  const endTick = reader.u64Number();
  const remainingTicks = reader.u16();
  const plannedDuration = reader.u16();
  const handNumber = reader.u16();
  const handProgressTicks = reader.u16();
  const handTotalTicks = reader.u16();
  const dealerSimId = reader.u32();
  const nextTurnSimId = reader.u32();
  const lastWinnerSimId = reader.bool() ? reader.u32() : null;
  const autonomous = reader.bool();
  const count = reader.u32();
  const participants: CardParticipantView[] = [];
  for (let i = 0; i < count; i++) participants.push(readParticipant(reader));
  const lastReaction = reader.bool() ? readReaction(reader) : null;
  const resolvedCheat = reader.bool() ? readCheat(reader) : null;
  return {
    sessionId,
    table,
    hostSimId,
    phase,
    startTick,
    endTick,
    remainingTicks,
    plannedDuration,
    handNumber,
    handProgressTicks,
    handTotalTicks,
    dealerSimId,
    nextTurnSimId,
    lastWinnerSimId,
    autonomous,
    participants,
    lastReaction,
    resolvedCheat,
  };
}

export function decodeCardGameSetup(bytes: Uint8Array): CardGameSetupView | null {
  if (bytes.byteLength === 0) return null;
  const reader = new Reader(bytes);
  if (reader.u8() !== WIRE_VERSION) fail('Unsupported card game setup wire version.');
  const table = reader.u32();
  const host = reader.u32();
  const hostSimId = reader.u32();
  const freeChairs = reader.u8();
  const durationCount = reader.u8();
  const validDurations: number[] = [];
  for (let i = 0; i < durationCount; i++) validDurations.push(reader.u16());
  const companionCount = reader.u32();
  const companions: CardCompanionOption[] = [];
  for (let i = 0; i < companionCount; i++) companions.push(readCompanion(reader));
  const hostReason = readReason(reader);
  reader.done();
  return { table, host, hostSimId, freeChairs, validDurations, companions, hostReason };
}

export function decodeCardGameSession(bytes: Uint8Array): CardGameSessionView | null {
  if (bytes.byteLength === 0) return null;
  const reader = new Reader(bytes);
  if (reader.u8() !== WIRE_VERSION) fail('Unsupported card game session wire version.');
  const session = readSession(reader);
  reader.done();
  return session;
}

export function decodeActiveCardGames(bytes: Uint8Array): CardGameSessionView[] {
  if (bytes.byteLength === 0) return [];
  const reader = new Reader(bytes);
  if (reader.u8() !== WIRE_VERSION) fail('Unsupported card game list wire version.');
  const count = reader.u32();
  const sessions: CardGameSessionView[] = [];
  for (let i = 0; i < count; i++) sessions.push(readSession(reader));
  reader.done();
  return sessions;
}
