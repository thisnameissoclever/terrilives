function isBookIndex(value: number): boolean { return Number.isInteger(value) && value >= 0 && value < 0xffffffff; }

import type { SimHandle } from './wasm/terri_wasm.js';
import { parseTopicTable, type TopicRow } from './topic-table.js';
import { bandsInHundredths, type ReactionBands } from './reaction-band.js';
import type { WeatherTuning } from './render/weather.js';
import type { ActionQueueRow, OrderEvent, OrderEventBatch } from './ui/player-orders.js';
import type { WorkConflict } from './ui/work-order-confirmation.js';
import { decodeRoomUnit, decodeRoomBoolean, decodeRoomSummary, decodeRoomTiles, decodeRoomPredecessors, decodeBuildReview,
  decodeBuildError, encodeRoomChoices, encodeRoomName, checkBuildToken, RoomWireError, EMPTY_ROOM_CHOICES,
  type BuildToken, type RoomChoices, type Point } from './rooms/codec.js';
import { parseBuildFailureReport, type BuildFailureReport } from './rooms/failure.js';
import { decodeActivityStatus, type ActivityStatus } from './activity-status.js';
import { decodeAdminAffinities, decodeAdminApply, decodeAdminBegin, decodeAdminJobOptions, decodeAdminLimits, decodeAdminTraitSkills, decodeAdminBills, decodeAdminMoodlets, decodeAdminPerson,
  decodeAdminRepetition, decodeAdminTimers, decodeAdminUndo, encodeAdminChange, type AdminApplyResult,
  type AdminBeginResult, type AdminBills, type AdminChange, type AdminJobOption, type AdminLimits, type AdminMoodlet, type AdminPerson,
  type AdminRepetition, type AdminTimer, type AdminUndoResult } from './admin/codec.js';
import { decodeCharacterCatalog, decodeCharacterSnapshot, decodeCharacterResults, decodeCharacterAppearances,
  encodeCreateCharacter, encodeEditCharacter } from './character/codec.js';
import type { CharacterDraftV1, CharacterPatchV1 } from './character/schema.js';
import { decodePurchaseQuote, decodeSaleQuote, decodeAutomaticRead } from './books/commerce-codec.js';
import { decodeBookCatalogue, decodeBookCopies, decodeBookMemory, decodeBookResults,
  decodeBookShelves, decodeModelFacts, shelfEntity, type ModelFacts, type BookTitle } from './books/codec.js';
import { decodeWindowCatalogue, decodeWindowPreview, type WindowDefinition,
  type WindowEditPreview } from './architecture/windows.js';
import {
  decodeActiveCardGames,
  decodeCardGameSession,
  decodeCardGameSetup,
  type CardGameSessionView,
  type CardGameSetupView,
} from './card-games/codec.js';
import {
  decodeActiveGathering,
  decodeGatheringPlanner,
  decodeNeighborhoodOverview,
  type ActiveGatheringView,
  type GatheringGuestView,
  type GatheringNeighborOptionView,
  type GatheringPlannerView,
  type NeighborhoodNeighborView,
  type NeighborhoodOverview,
} from './gatherings/codec.js';
import {
  decodeActiveCareerOffer,
  decodeCareerMinigameSummary,
  type ActiveCareerOfferView,
  type CareerMinigameSummaryView,
  type CareerSettlementView,
} from './career-minigames/codec.js';

export type {
  ActiveCareerOfferView,
  ActiveGatheringView,
  CareerMinigameSummaryView,
  CareerSettlementView,
  GatheringGuestView,
  GatheringNeighborOptionView,
  GatheringPlannerView,
  NeighborhoodNeighborView,
  NeighborhoodOverview,
};

/**
 * The simulation refused to save: a queue that holds an admin command cannot
 * be saved ([AP-save-queue] in `docs/specs/2026-11-20-admin-panel.md`). The
 * admin panel's changes drain in the call that sends them, so none should
 * ever wait there; this says so loudly if one does, rather than storing
 * nothing as though it were a save.
 */
export class SaveRefusedError extends Error {
  constructor() {
    super('The simulation refused to save: an admin change is waiting in the command queue.');
    this.name = 'SaveRefusedError';
  }
}

/** Personal factors and recent repetition, read together without advancing time. */
export interface SimDetails {
  readonly sleepOffsetTicks: number;
  readonly drain: readonly number[];
  readonly refill: readonly number[];
  readonly repeated: readonly {
    key: string;
    object: string;
    activity: string;
    repetition: number;
  }[];
}

/**
 * Where a person stands in one content skill ([SK-hud]): whole levels
 * completed, the fraction of the next level already practised, and the
 * fraction of the whole ladder climbed.
 */
export interface SkillStanding {
  readonly level: number;
  readonly progress: number;
  readonly mastery: number;
}

/** The five words a person's feeling about an affinity kind reads as ([OA-hud]). */
export type AffinityWord = 'Loves' | 'Likes' | 'Indifferent' | 'Dislikes' | 'Hates';

const AFFINITY_WORDS: readonly string[] = ['Loves', 'Likes', 'Indifferent', 'Dislikes', 'Hates'];

function isAffinityWord(word: string): word is AffinityWord {
  return AFFINITY_WORDS.includes(word);
}

/**
 * What a subject reads as in the Likes and dislikes view: the same five words,
 * or the empty string for a subject the person cannot offer, such as Work for
 * someone without a job ([RT-shell] in docs/specs/2026-11-22-richer-topics.md).
 */
export type SubjectWord = AffinityWord | '';

function isSubjectWord(word: string): word is SubjectWord {
  return word === '' || isAffinityWord(word);
}

export interface BedPlace { readonly bed: number; readonly ordinal: number; }
export interface BedPlaceStatus extends BedPlace {
  readonly label: string;
  readonly assignee: number | null;
  readonly occupant: number | null;
  readonly assigneeName: string | null;
  readonly occupantName: string | null;
}
/** One person's standing in their job - rule 18 of the careers spec. */
export interface CareerReport {
  readonly path: number;
  readonly level: number;
  readonly levels: number;
  readonly pay: number;
  readonly payMin: number;
  readonly payMax: number;
  /** Shifts completed in the current week. */
  readonly shifts: number;
  /** The mean score so far this week, or null before a shift. */
  readonly mean: number | null;
  /** The last review's performance, or null before a review. */
  readonly last: number | null;
  readonly poor: number;
  readonly good: number;
  readonly advanceWeeks: number;
  readonly jobSatisfaction: number;
  readonly warned: boolean;
  /** 1 after three good reviews in a row, -1 after three poor, else 0. */
  readonly trend: -1 | 0 | 1;
  readonly poorThreshold: number;
  readonly goodThreshold: number;
}

export interface CareerWeek {
  readonly week: number;
  readonly performance: number;
  /** 0 none, 1 promotion, 2 raise, 3 demotion, 4 dismissal, 5 a change of path. */
  readonly event: number;
}

export interface CareerFactors {
  readonly fit: number;
  readonly traitFit: number;
  readonly socialCapacity: number;
  readonly socialDemand: number;
  readonly mastery: number;
  readonly mood: number;
}

export interface CareerResult {
  readonly sequence: bigint;
  readonly agent: number;
  readonly reason: string | null;
}

/** The stage of an illness's course (issue 380): it worsens, peaks, then eases. */
export type IllnessStage = 'worsening' | 'peak' | 'easing';

/** Stage codes as `illness_of` writes them. */
const ILLNESS_STAGES: readonly IllnessStage[] = ['worsening', 'peak', 'easing'];

/** A housemate's illness as the screens read it; the length stays hidden. */
export interface IllnessStatus {
  /** The tuning's kind code. */
  readonly kind: number;
  /** Whole game days since it began, 0 on the first day. */
  readonly daysSoFar: number;
  readonly stage: IllnessStage;
}

/**
 * A worker's sick day (illness slice 2): kept home for the open shift from
 * `startTick` to `endTick`, or a last settled shift that was a sick day, with
 * the `score` that joined the week out of the full shift's `base`. `kind` is
 * the code of the illness kind that kept them home, kept after it ends.
 */
export type SickDayStatus =
  | { readonly state: 'home'; readonly startTick: number; readonly endTick: number; readonly kind: number }
  | { readonly state: 'settled'; readonly score: number; readonly base: number; readonly kind: number };

/** What sending a worker kept home sick to work now would come to (`SimBridge.goToWorkEstimateOf`). */
export interface GoToWorkEstimate {
  /** The tick they would clock in, or while on the way the tick they are expected to. */
  readonly arrivalTick: number;
  /** The shift's pay in cents for the minutes from that arrival to the end. */
  readonly payCents: number;
  /** Whole points off the shift's score for arriving then. */
  readonly latePoints: number;
  /** Whole points off the shift's score for staying home: the sick day's share. */
  readonly stayHomePoints: number;
}

/**
 * What the Go to work box shows for one person ([CT-web] item 2 of the
 * Career tab spec). Due, late, early and sick (kept home for a started
 * shift, illness slice 2) name the shift with its start and end and the tick
 * from which the command applies; early with no shift in
 * the coming week and every other state leave what they do not know null,
 * and at work keeps only the end of the shift.
 */
export type GoToWorkState = 'none' | 'due' | 'late' | 'early' | 'atWork' | 'outbound' | 'inbound' | 'sick';

export interface GoToWorkStatus {
  readonly state: GoToWorkState;
  readonly startTick: number | null;
  readonly endTick: number | null;
  readonly opensTick: number | null;
}

/** The runtime's state numbers, in order. */
const GO_TO_WORK_STATES: readonly GoToWorkState[] = ['none', 'due', 'late', 'early', 'atWork', 'outbound', 'inbound', 'sick'];

export interface CareerShiftSource {
  readonly path: number;
  readonly level: number;
  readonly basePay: number | null;
}

/** One reviewed week's score inputs ([CT-web] item 3): means over its scored shifts, missed minutes summed. */
export interface CareerInputWeek {
  readonly week: number;
  /** The career row held during the week. */
  readonly career: number;
  readonly path: number;
  readonly level: number;
  readonly shifts: number;
  readonly attended: number;
  readonly fit: number;
  readonly traitFit: number;
  readonly socialCapacity: number;
  /** The job's social demand, 0 to 1. */
  readonly socialDemand: number;
  readonly mastery: number;
  readonly mood: number;
  readonly missedMinutes: number;
  /** Dollars per shift held during the week, before the review's outcome. */
  readonly pay: number;
  /** Sources in scored-shift order, present for exceptional weeks. */
  readonly sources?: readonly CareerShiftSource[];
}

/** The inputs of the last scored shift ([CT-web] item 4). */
export interface CareerShiftInputs {
  readonly fit: number;
  readonly traitFit: number;
  readonly socialCapacity: number;
  readonly mastery: number;
  readonly mood: number;
  readonly missedMinutes: number;
  readonly attended: boolean;
}

/** The refusal for a shift beyond the Go to work window; its text names the window. */
const NOT_DUE_REFUSAL = 7;

/**
 * The Go to work window in words ([CT-strings] S-r7): two hours at the
 * shipped 120, otherwise whole hours or else minutes. A tick is a minute.
 */
function windowWords(ticks: number): string | null {
  if (!Number.isSafeInteger(ticks) || ticks <= 0) return null;
  if (ticks === 120) return 'two hours';
  if (ticks % 60 === 0) return ticks === 60 ? '1 hour' : `${ticks / 60} hours`;
  return `${ticks} minutes`;
}

/** A tick as the runtime sends it: a whole, non-negative number. */
const isTick = (value: number) => Number.isSafeInteger(value) && value >= 0;

const CAREER_REASONS: Readonly<Record<number, string>> = {
  1: 'That person is no longer here.',
  2: 'Not while they are at work or on the way.',
  3: 'That career path is not known.',
  // Issue 296, [WS-shell] item 5. Functional text, for the owner's review.
  4: 'That shift is not offered at this level.',
  5: 'This person has no job.',
  6: 'They already work that shift.',
  // Issues 311 and 317, [CT-strings] S-r8. Code 7 is worded from the window.
  8: 'They cannot find a way out to work.',
};

/**
 * One shift a level offers (issue 296, [WS-shell] item 6): its index at the
 * level, 0 for the standard shift; its kind, 0 to 3, or null when it cannot
 * be named; its working-day mask, start and length in ticks of the day
 * clock; and its weight, the chance of a hire drawing it relative to the
 * level's other offered shifts.
 */
export interface CareerShift {
  readonly index: number;
  readonly kind: number | null;
  readonly workingDays: number;
  readonly shiftStart: number;
  readonly shiftTicks: number;
  readonly weight: number;
}

/** The runtime's offered shifts, six numbers each; empty when any is unusable. */
function careerShifts(values: ArrayLike<number>): CareerShift[] {
  if (values.length % 6 !== 0) return [];
  const shifts: CareerShift[] = [];
  for (let at = 0; at < values.length; at += 6) {
    const [index, kind, shiftStart, shiftTicks, workingDays, weight] = Array.from(values).slice(at, at + 6);
    if (![index, kind, shiftStart, shiftTicks, workingDays, weight].every(isU32) || weight === 0) return [];
    if (shifts.some(shift => shift.index === index)) return [];
    shifts.push({ index, kind: kind <= 3 ? kind : null, workingDays, shiftStart, shiftTicks, weight });
  }
  return shifts;
}

export interface BedAssignmentResult {
  readonly sequence: bigint;
  readonly agent: number;
  readonly place: BedPlace | null;
  readonly reason: string | null;
}
const BED_ASSIGNMENT_REASONS: Readonly<Record<number, string>> = {
  1: 'That Sim is no longer here.',
  2: 'That bed is no longer here.',
  3: 'That sleeping place is not available.',
  4: 'That place is assigned to another Sim.',
};

/**
 * `SimCommand`'s variant indices, which are **wire format** rather than
 * an internal detail. They are the numbers postcard writes for the enum
 * declared in `crates/terri-core/src/command.rs`, in declaration order,
 * and the golden byte vector in that file's tests is where they are
 * pinned. Renumbering one here without renumbering it there would send
 * a command that decodes as a different command entirely.
 */
const VARIANT_SELECT = 0;
const VARIANT_USE_OBJECT = 1;
const VARIANT_CANCEL_INTENTS = 2;
const VARIANT_SET_SPEED = 3;
const VARIANT_TALK_TO = 4;
const VARIANT_USE_OBJECT_FIRST = 5;
const VARIANT_TALK_TO_FIRST = 6;

/**
 * Every new browser order crosses this gate before anything is staged.
 * `label` is the order's own label as the menu draws it, such as "Grab a
 * snack", or null for an order whose drawn label the bridge cannot reach: a
 * book order carries only the action id (`readBook`'s `action`, an internal
 * name, not the menu's text), and a chore or the dishes carry none.
 */
export type OrderGate = (
  participants: readonly number[], submit: (approval?: string) => boolean, label: string | null,
) => boolean;

function isU64Text(value: string): boolean {
  return /^(0|[1-9][0-9]*)$/.test(value) && BigInt(value) <= 0xffffffffffffffffn;
}
function wireNumber(value: string): number {
  if (value.trim() === '' || !Number.isFinite(Number(value))) throw new Error('Malformed player-order number.');
  return Number(value);
}
function wireEntity(value: string): number {
  const entity = wireNumber(value);
  if (!isU32(entity)) throw new Error('Malformed player-order entity.');
  return entity;
}
function wireIdentity(value: string): string {
  if (!isU64Text(value)) throw new Error('Malformed player-order identity.');
  return value;
}

export interface PlacementPreview {
  readonly valid: boolean;
  readonly reason: string | null;
  readonly x: number;
  readonly y: number;
  readonly facing: number;
  readonly width: number;
  readonly depth: number;
  readonly sprite: number;
  readonly foreground: number | null;
}

/** Stable Rust refusal codes; player-facing wording lives only here. */
/** The drain's answer to a move-in ([CS-command]). */
export interface HousemateResult {
  /** Why the newcomer did not move in, or null when they did. */
  readonly reason: string | null;
  /** The newcomer's entity index, or null when nobody moved in. */
  readonly sim: number | null;
  /** How many move-ins this world has handled, this one included. */
  readonly handled: number;
}

const HOUSEMATE_REASONS: Readonly<Record<number, string>> = {
  1: 'The household is full.',
  2: 'Give them a name that fits.',
  3: 'That personality is not available.',
  4: 'Choose fewer traits.',
  5: 'That trait is not available.',
  6: 'Each trait once.',
  7: 'There is no way in for them.',
  8: 'Choose a whole instinct value from 0 to 100.',
};

export function housemateReason(code: number): string | null {
  return code === 0 ? null : HOUSEMATE_REASONS[code] ?? 'They could not move in.';
}

/** The drain's answer to an edit of a living person ([ES-atomic]). */
export interface EditResult {
  /** Why the edit was refused, or null when it was applied. */
  readonly reason: string | null;
  /** The edited person's entity index, or null when nothing changed. */
  readonly sim: number | null;
  /** How many edits this world has handled, this one included. */
  readonly handled: number;
}

/** Refusal lines for an edit, by the simulation's code ([ES-atomic]). Functional text: plain. */
const EDIT_REASONS: Readonly<Record<number, string>> = {
  1: 'That person is no longer here.',
  2: 'Give them a name that fits.',
  3: 'That personality is not available.',
  4: 'Choose fewer traits.',
  5: 'That trait is not available.',
  6: 'Each trait once.',
  7: 'That relative is no longer here.',
  8: 'Each relative once.',
  9: 'They cannot be their own relative.',
};

export function editReason(code: number): string | null {
  if (code === 0) return null;
  return EDIT_REASONS[code] ?? 'The changes could not be made.';
}

const PLACEMENT_REASONS: Readonly<Record<number, string>> = {
  1: 'Choose a whole tile and a supported direction.',
  2: 'That furniture is no longer available.',
  3: 'This direction has no matching artwork.',
  4: 'This lot layout does not support furniture editing.',
  5: 'Keep the entire object inside the lot.',
  6: 'That position overlaps a wall.',
  7: 'That position overlaps other furniture.',
  8: 'Wait until nobody is using or approaching this object.',
  9: 'A Sim is standing there.',
  10: 'That position blocks a Sim’s route.',
  11: 'Leave every object reachable.',
  12: 'That would make a doorway unreachable.',
  13: 'Keep the front-door landing clear and reachable.',
  14: 'The household cannot afford that.',
  15: 'That furniture is not for sale.',
  17: 'That colour is not available.',
  // Issue 298, [WB-beds]: functional text proposed for the owner's review.
  21: 'Beds can only go inside a room.',
};

/** The household status panel's bills numbers ([WB-panel]); amounts are cents, days are day indices. */
export interface BillsOverview {
  readonly fundsCents: number;
  /** Every unpaid bill with its fees, and the next bills as expected. */
  readonly keepAsideCents: number;
  readonly shortfallCents: number;
  /** The day index the next bills are due; the HUD shows it as `Day n + 1`. */
  readonly nextDueDay: number;
  readonly overdueCents: number;
  readonly overdueFeeCents: number;
  readonly daysPerMonth: number;
  readonly graceDays: number;
  readonly lateFeePercent: number;
  readonly lateFeeCapPercent: number;
  readonly monthDays: number;
  /** The month length the current month is counted under. */
  readonly monthLength: number;
  /** Every unpaid bill with its fees, overdue or not. */
  readonly unpaidCents: number;
  /** The earliest unpaid bill's due day, or null while nothing is unpaid. */
  readonly unpaidDueDay: number | null;
  /**
   * The earliest unpaid bill not yet overdue, even while an older one is: its due day and the day it is
   * overdue from, or null while there is none.
   */
  readonly pendingDueDay: number | null;
  readonly pendingOverdueFromDay: number | null;
}

/** A bill's kind: 0 rent, 1 electricity, 2 water, 3 transportation. */
export type BillKind = 0 | 1 | 2 | 3;

/** One of the next bills ([WB-panel]). */
export interface NextBill {
  readonly kind: BillKind;
  readonly soFarCents: number;
  readonly expectedCents: number;
}

/**
 * One line of a next bill: 0 the base charge (`count` days counted), 1
 * indoor tiles, 2 outdoor tiles (`count` today's tiles, `tileDays` the
 * tiles summed over the days counted), 3 a use kind, 4 a daily kind (both
 * by `kindIndex`), 5 trips to work. `amountCents` is the line's share of
 * the bill so far; a bill's lines add up to it.
 */
export interface BillLine {
  readonly line: 0 | 1 | 2 | 3 | 4 | 5;
  readonly kindIndex: number;
  readonly count: number;
  readonly unitCents: number;
  readonly amountCents: number;
  readonly tileDays: number;
}

/** An issued bill; `paidDay` is null while it is unpaid. */
export interface IssuedBill {
  readonly kind: BillKind;
  readonly dueDay: number;
  readonly amountCents: number;
  readonly feeCents: number;
  readonly paidDay: number | null;
}

/** The labels of the usage kinds a bill line names. */
export interface BillKindLabels {
  readonly uses: readonly string[];
  readonly daily: readonly string[];
}

function wholeCents(value: number): boolean {
  return Number.isSafeInteger(value) && value >= 0;
}

function billKind(value: number): value is BillKind {
  return Number.isInteger(value) && value >= 0 && value <= 3;
}

/** Reads `bills_overview`; null for an empty list or anything malformed. */
export function parseBillsOverview(values: readonly number[]): BillsOverview | null {
  if (values.length !== 16) return null;
  const [fundsCents, keepAsideCents, shortfallCents, nextDueDay, overdueCents, overdueFeeCents,
    daysPerMonth, graceDays, lateFeePercent, lateFeeCapPercent, monthDays, monthLength, unpaidCents,
    unpaidDue, pendingDue, pendingOverdueFrom] = values;
  if (!Number.isSafeInteger(fundsCents)) return null;
  if (![keepAsideCents, shortfallCents, overdueCents, overdueFeeCents, unpaidCents].every(wholeCents)) return null;
  if (![nextDueDay, daysPerMonth, graceDays, lateFeePercent, lateFeeCapPercent, monthDays, monthLength].every(isU32)) {
    return null;
  }
  if (daysPerMonth < 1 || graceDays >= daysPerMonth || lateFeePercent > 100 || lateFeeCapPercent > 100) return null;
  if (monthLength < 1 || monthDays > monthLength || shortfallCents > keepAsideCents) return null;
  if (unpaidCents > keepAsideCents || overdueCents + overdueFeeCents > unpaidCents) return null;
  // Each day is -1 while there is no such bill, and a day index otherwise.
  const day = (value: number) => (value === -1 ? null : isU32(value) ? value : undefined);
  const unpaidDueDay = day(unpaidDue), pendingDueDay = day(pendingDue), pendingOverdueFromDay = day(pendingOverdueFrom);
  if (unpaidDueDay === undefined || pendingDueDay === undefined || pendingOverdueFromDay === undefined) return null;
  if ((unpaidDueDay === null) !== (unpaidCents === 0) || (pendingDueDay === null) !== (pendingOverdueFromDay === null)) {
    return null;
  }
  if (pendingDueDay !== null && pendingOverdueFromDay !== null
    && (unpaidDueDay === null || pendingDueDay < unpaidDueDay || pendingOverdueFromDay < pendingDueDay)) return null;
  return { fundsCents, keepAsideCents, shortfallCents, nextDueDay, overdueCents, overdueFeeCents,
    daysPerMonth, graceDays, lateFeePercent, lateFeeCapPercent, monthDays, monthLength, unpaidCents,
    unpaidDueDay, pendingDueDay, pendingOverdueFromDay };
}

/** Reads `bills_next`; empty for anything malformed. */
export function parseNextBills(values: readonly number[]): NextBill[] {
  if (values.length % 3 !== 0) return [];
  const bills: NextBill[] = [];
  for (let at = 0; at < values.length; at += 3) {
    const [kind, soFarCents, expectedCents] = values.slice(at, at + 3);
    if (!billKind(kind) || !wholeCents(soFarCents) || !wholeCents(expectedCents)) return [];
    if (bills.length > 0 && kind <= bills[bills.length - 1].kind) return [];
    bills.push({ kind, soFarCents, expectedCents });
  }
  return bills;
}

/** Reads `bills_lines`; empty for anything malformed. */
export function parseBillLines(values: readonly number[]): BillLine[] {
  if (values.length % 6 !== 0) return [];
  const lines: BillLine[] = [];
  for (let at = 0; at < values.length; at += 6) {
    const [line, kindIndex, count, unitCents, amountCents, tileDays] = values.slice(at, at + 6);
    if (!Number.isInteger(line) || line < 0 || line > 5) return [];
    if (!isU32(kindIndex) || !wholeCents(count) || !wholeCents(unitCents) || !wholeCents(amountCents)
      || !wholeCents(tileDays)) return [];
    lines.push({ line: line as BillLine['line'], kindIndex, count, unitCents, amountCents, tileDays });
  }
  return lines;
}

/** Reads `bills_overdue` and `bills_last_month`; empty for anything malformed. */
export function parseIssuedBills(values: readonly number[]): IssuedBill[] {
  if (values.length % 5 !== 0) return [];
  const bills: IssuedBill[] = [];
  for (let at = 0; at < values.length; at += 5) {
    const [kind, dueDay, amountCents, feeCents, paidDay] = values.slice(at, at + 5);
    if (!billKind(kind) || !isU32(dueDay) || !wholeCents(amountCents) || amountCents === 0
      || !wholeCents(feeCents)) return [];
    if (paidDay !== -1 && (!isU32(paidDay) || paidDay < dueDay)) return [];
    bills.push({ kind, dueDay, amountCents, feeCents, paidDay: paidDay === -1 ? null : paidDay });
  }
  return bills;
}

/** One object for sale - [BM-shell]. */
export interface CatalogueItem {
  readonly model?: ModelFacts;
  /** The pack object index a purchase names. */
  readonly definition: number;
  readonly name: string;
  readonly details?: import('./ui/object-identity.js').ObjectDetails;
  readonly price: number;
  /** Bit `n` set for each facing code `n` the object has art for. */
  readonly facings: number;
  readonly baseFacing: number;
  /** Bit `n` set for each need index `n` the object is good for ([CB-serves]). */
  readonly needs: number;
}

/** Whether a placed object would sell, and for how much - [SL-shell]. */
export interface SalePreview {
  readonly reason: string | null;
  /** What the sale would pay back; zero when it would not sell. */
  readonly payout: number;
}

/** What the drain did with the last colourway change ([RC-command]). */
export interface ColourwayResult {
  readonly object: number;
  readonly reason: string | null;
  readonly colourway: number;
}

/** What the drain did with the last sale; `payout` is zero when nothing sold. */
export interface SaleResult {
  readonly object: number;
  readonly reason: string | null;
  readonly payout: number;
}

/** What the drain did with the last purchase; `object` is null when nothing was bought. */
export interface PurchaseResult {
  readonly definition: number;
  readonly x: number;
  readonly y: number;
  readonly facing: number;
  readonly reason: string | null;
  readonly object: number | null;
}

/** A wall edit's refusal, worded for the Walls tool - [WT-shell]. Same codes. */
export interface WallEditPreview {
  readonly valid: boolean;
  readonly reason: string | null;
  /** The stable refusal code, zero when valid. */
  readonly code: number;
}

/** The refusal code for a line the tool may not change at all: the outside wall. */
export const WALL_OUT_OF_BOUNDS = 5;

const WALL_REASONS: Readonly<Record<number, string>> = {
  1: 'Choose a line between two floor tiles.',
  4: "This house's walls cannot be changed.",
  5: 'The outside wall cannot be changed here.',
  6: 'A wall there would cut through furniture.',
  8: 'Someone is using something across that line.',
  9: 'Someone is standing on that line.',
  10: "A wall there would block someone's way.",
  11: 'A wall there would leave furniture out of reach.',
  12: 'A wall there would block access to a doorway.',
  13: 'A wall there would cut off the front-door landing.',
  18: 'Fit the entire window into a solid wall.',
  19: 'A window cannot cross a wall junction.',
  20: 'Select the whole window to change it.',
  // Issue 298, [WB-beds]: functional text proposed for the owner's review.
  22: 'That change would leave a bed outside.',
};

/** An open line or doorway that gives furniture an approach from floor nobody reaches. */
const OPENING_OUT_OF_REACH = 'That opening would leave furniture facing a space nobody can reach. Make a way into that space first.';

/** `state` is the requested wall state: 0 open, 1 wall, 2 doorway. */
export function wallReason(code: number, state?: number): string | null {
  if (code === 11 && (state === 0 || state === 2)) return OPENING_OUT_OF_REACH;
  return code === 0 ? null : WALL_REASONS[code] ?? 'That change is not possible.';
}

/** Window edits share stable wall refusal codes and literal explanations. */
export function windowReason(code: number): string | null {
  if (code === 5) return 'Keep the entire window on an editable wall.';
  return wallReason(code);
}

/**
 * Why a floor change was refused ([FL-tool]). The codes live here with the
 * wall tool's rather than in the tool, so one place knows what a refusal
 * number means. Both are reachable only through a hostile or stale request:
 * the tool refuses a point off the lot before asking, and it offers no
 * covering the content does not have.
 */
const FLOOR_REASONS: Readonly<Record<number, string>> = {
  1: 'That floor is not one of these.',
  5: 'That tile is not on the lot.',
};

/**
 * What one person can be to another ([FM-tie]). The codes are the wire's,
 * and NO_RELATION is one past them so the list grows by appending.
 */
export const RELATION_WORDS = ['partner', 'parent', 'child', 'sibling'] as const;
export const NO_RELATION = 4;

/** Little-endian `u32` words in one activity log record ([AL-record]). */
export const ACTIVITY_LOG_RECORD_WORDS = 12;

/** The plain word for a relation code, or null when there is no tie. */
export function relationWord(code: number): string | null {
  return RELATION_WORDS[code] ?? null;
}

/** Why a land purchase was refused, as `last_land_result` numbers it. */
export function landReason(code: number): string {
  switch (code) {
    case 1: return 'That side of the lot is not known.';
    case 2: return 'This house\'s walls cannot be changed, so its land cannot grow.';
    case 3: return 'The lot cannot grow any further on that side.';
    case 4: return 'There is not enough money for this land.';
    default: return `The land could not be bought (reason ${code}).`;
  }
}

/** One strip of land as the simulation prices it (land expansion, issue 254). */
export interface LandQuote {
  readonly side: 0 | 1 | 2;
  /** Along the lot's side and away from it, in tiles. */
  readonly length: number;
  readonly depth: number;
  readonly area: number;
  readonly priceCents: number;
  /** The household's cents after the purchase; negative when it cannot afford it. */
  readonly remainingCents: number;
  readonly affordable: boolean;
}

/** What the drain did with the last land purchase. */
export interface LandResult {
  readonly side: number;
  /** 0 when the land was bought; else the refusal `landReason` names. */
  readonly reason: number;
  readonly chargedCents: number;
}

export function floorReason(code: number): string {
  return FLOOR_REASONS[code] ?? 'That change is not possible.';
}

/**
 * The refusal codes a room's doorway can mend: a sim's way, furniture, or a
 * portal's landing cut off by the outline. Not the front door itself: since
 * [RD-root] a room meets that refusal only while the door's tile is not open
 * floor, with something on it or off the lot, which no doorway changes.
 */
export const DOORWAY_MENDS: ReadonlySet<number> = new Set([10, 11, 13]);

/** A room's refusal, worded for the Room tool - [RT-shell]. Same codes. */
const ROOM_REASONS: Readonly<Record<number, string>> = {
  1: "Choose the doorway on the room's outline.",
  4: "This house's walls cannot be changed.",
  5: 'Keep the room inside the lot.',
  6: 'The room would cut through furniture.',
  8: "Someone is using something across the room's outline.",
  9: "Someone is standing on the room's outline.",
  10: "The room would block someone's way.",
  11: 'The room would leave furniture out of reach.',
  12: 'The room would block access to a doorway.',
  13: 'The room would cut off the front-door landing.',
  20: 'Remove the window before changing this room.',
  // Issue 298, [WB-beds]: functional text proposed for the owner's review.
  22: 'That change would leave a bed outside.',
};

export function roomReason(code: number): string | null {
  if (code >= 18 && code < 20) return wallReason(code);
  return code === 0 ? null : ROOM_REASONS[code] ?? 'That room is not possible.';
}

/** One line between two tiles, as `wall_edges` numbers it: axis 0 vertical. */
export interface EdgeLine {
  readonly axis: 0 | 1;
  readonly x: number;
  readonly y: number;
}

/** A room's preview: a wall edit's, and whether building it changes anything. */
export interface RoomPreview extends WallEditPreview {
  readonly changes: boolean;
}

/** What the drain did with the last room - [RT-boundary]. */
export interface RoomResult {
  readonly corners: readonly [number, number, number, number];
  readonly doorway: EdgeLine | null;
  readonly reason: string | null;
  /** The stable refusal code, zero when the room was built. */
  readonly code: number;
}

function placementReason(code: number): string | null {
  return code === 0 ? null : PLACEMENT_REASONS[code] ?? 'This placement is unavailable.';
}

/** A room's doorway as the boundary takes it: three numbers, or none. */
function roomDoorway(doorway: EdgeLine | null): Float64Array {
  return new Float64Array(doorway === null ? [] : [doorway.axis, doorway.x, doorway.y]);
}

/** The eight numbers `placement_preview` and `purchase_preview` both return. */
function previewOf(values: ArrayLike<number>): PlacementPreview {
  return { valid: values[0] === 0, reason: placementReason(values[0]),
    x: values[1], y: values[2], facing: values[3], width: values[4], depth: values[5],
    sprite: values[6], foreground: values[7] < 0 ? null : values[7] };
}

/** postcard's `Option` discriminant: one byte, 0 for none, 1 for some. */
const OPTION_NONE = 0;
const OPTION_SOME = 1;

/**
 * Whether `value` is something a postcard `u32` can hold.
 *
 * Checked before encoding rather than coerced, and the difference
 * matters: `value >>> 0` would turn `-1` into 4294967295 and `3.7` into
 * 3, so a caller's mistake would arrive at the simulation as a
 * perfectly well-formed command naming an entity it never meant. A
 * command that is refused is a bug someone can see.
 */
function isU32(value: number): boolean {
  return Number.isInteger(value) && value >= 0 && value <= 0xffffffff;
}

/**
 * Appends `value` as postcard's unsigned LEB128 varint: seven payload
 * bits per byte, low group first, high bit set on every byte but the
 * last. Callers check `isU32` first.
 */
function pushVarint(out: number[], value: number): void {
  let remaining = value >>> 0;
  while (remaining >= 0x80) {
    out.push((remaining & 0x7f) | 0x80);
    // Unsigned shift, so the 32nd bit does not sign-extend the way `>>`
    // would and a value above 2^31 still terminates.
    remaining >>>= 7;
  }
  out.push(remaining);
}

/**
 * Zero-copy view over simulation state living in WASM linear memory.
 *
 * CRITICAL: WASM memory can grow, and growth DETACHES every existing
 * typed-array view over the old ArrayBuffer. A detached view reads as
 * empty or throws. Views are therefore constructed fresh on every access
 * rather than cached. Constructing a typed-array view is a pointer-plus-
 * length operation with no copying, so this is cheap; caching them is
 * the classic bug in this pattern, not an optimisation.
 *
 * Three things must be re-read on every access, not two:
 *   1. `memory.buffer`, because growth replaces the ArrayBuffer and
 *      detaches the old one. The `WebAssembly.Memory` object itself is
 *      stable, which is why it is safe to hold; its `.buffer` is not.
 *   2. the pointer, because the underlying `Vec` reallocates on growth
 *      and moves.
 *   3. the length, because spawns change the entity count.
 * Caching any one of the three is the same bug wearing a different hat.
 *
 * The `WebAssembly.Memory` is injected rather than imported. wasm-pack
 * `--target web` emits a `_bg.wasm` that imports a `_bg.js` glue module
 * which only exists for `--target bundler`, so `import { memory } from
 * './wasm/terri_wasm_bg.wasm'` cannot resolve under Vite or Vitest.
 * Callers pass the `memory` field of the object `init()` resolves to.
 *
 * See ARCHITECTURE.md [D11] and risk [R1].
 */
export class SimBridge {
  private orderGate: OrderGate | null = null;
  private drainedCommands = 0;

  commandDrainRevision(): number { return this.drainedCommands; }

  setOrderGate(gate: OrderGate | null): void { this.orderGate = gate; }

  /** Every new browser order crosses this gate before anything is staged. */
  private stagePlayerOrder(
    participants: readonly number[], stage: (token: string) => boolean, label: string | null = null,
  ): boolean {
    let submitted = false;
    const submit = (approval?: string): boolean => {
      if (submitted) return false;
      submitted = true;
      const token = approval ?? this.workConflictsOf(participants).token;
      return isU64Text(token) && stage(token);
    };
    return this.orderGate ? this.orderGate(participants, submit, label) : submit();
  }

  /** A chore or dishes order has no menu label at this seam, so it gates with none. */
  private stageTypedPlayerOrder(participants: readonly number[], stage: () => boolean, label: string | null = null): boolean {
    return this.stagePlayerOrder(participants, token => stage() && this.handle.confirm_last_order(token), label);
  }
  canRecoverBook(copy: number): boolean { return this.handle.canRecoverBook(copy); }
  bookPurchasePrice(): number | null { return this.handle.automaticBookPrice() ?? null; }
  private modelsCache: ModelFacts[] | null = null;
  private titlesCache: BookTitle[] | null = null;

  modelFacts(): readonly ModelFacts[] { return this.modelsCache ??= decodeModelFacts(this.handle.modelMetadata()); }
  objectModel(entity: number): ModelFacts | undefined {
    if (!isBookIndex(entity)) return undefined;
    const id = this.handle.objectModelId(entity);
    return this.modelFacts().find(model => model.id === id);
  }
  bookCatalogue(): readonly BookTitle[] { return this.titlesCache ??= decodeBookCatalogue(this.handle.bookCatalogue()); }
  bookCopies() { return decodeBookCopies(this.handle.bookCopies(), this.bookCatalogue()); }
  bookShelves() { return decodeBookShelves(this.handle.bookShelves()); }
  bookShelfSlots(entity: number, reserved: boolean): readonly (number | null)[] {
    if (!isBookIndex(entity)) throw new Error('Invalid bookcase entity.');
    return Array.from(this.handle.bookShelfSlots(entity, reserved), id => id === 0xffffffff ? null : id);
  }
  bookState() {
    const copies = this.bookCopies(); const shelves = this.bookShelves().map(shelf => ({ ...shelf,
      visible: this.bookShelfSlots(shelf.entity, false), reserved: this.bookShelfSlots(shelf.entity, true) }));
    for (const shelf of shelves) {
      if (shelf.visible.length !== shelf.capacity || shelf.reserved.length !== shelf.capacity) throw new Error('Inconsistent shelf capacity.');
      for (let slot = 0; slot < shelf.capacity; slot++) {
        const physical = copies.find(c => c.location.kind === 'shelf' && shelfEntity(c.location.home.shelf) === shelf.entity && c.location.home.slot === slot);
        const home = copies.find(c => c.home && shelfEntity(c.home.shelf) === shelf.entity && c.home.slot === slot);
        if (shelf.visible[slot] !== (physical?.id ?? null) || shelf.reserved[slot] !== (home?.id ?? null)) throw new Error('Inconsistent book slot projection.');
      }
    }
    for (const copy of copies) if (copy.home && !shelves.some(s => s.entity === shelfEntity(copy.home!.shelf) && copy.home!.slot < s.capacity)) throw new Error('Unknown book home.');
    return { copies, shelves };
  }
  buyBook(title: string, shelf: number | null): boolean {
    return title.trim() !== '' && (shelf === null || isBookIndex(shelf)) && this.handle.buyBook(title, shelf ?? undefined);
  }
  transferBook(copy: number, shelf: number | null): boolean {
    return isBookIndex(copy) && (shelf === null || isBookIndex(shelf)) && this.handle.transferBook(copy, shelf ?? undefined);
  }
  readBook(agent: number, object: number, action: string, title: string, front: boolean): boolean {
    return isBookIndex(agent) && isBookIndex(object) && action.trim() !== '' && title.trim() !== ''
      && this.stageTypedPlayerOrder([agent], () => this.handle.readBook(agent, object, action, title, front));
  }
  pendingBookCommands(): number { return this.handle.pendingBookCommands(); }
  bookPurchaseQuote() { return decodePurchaseQuote(this.handle.bookPurchaseQuote()); }
  bookSaleQuote(shelf: number) { return decodeSaleQuote(this.handle.bookSaleQuote(shelf)); }
  buyAutomaticBook(quote: Uint8Array): boolean { return this.handle.buyAutomaticBook(quote); }
  sellBook(quote: Uint8Array): boolean { return this.handle.sellBook(quote); }
  recoverBook(copy: number): boolean { return isBookIndex(copy) && this.handle.recoverBook(copy); }
  automaticReadingChoice(person: number, object: number, action: string) {
    return isBookIndex(person) && isBookIndex(object)
      ? decodeAutomaticRead(this.handle.automaticReadingChoice(person, object, action)) : null;
  }
  takeBookResults() { return decodeBookResults(this.handle.takeBookResults()); }
  takeLegacyBookImportNotice(): boolean { return this.handle.takeLegacyBookImportNotice(); }
  bookInterest(agent: number, title: string, object?: number, action?: string): number | null {
    if (!isBookIndex(agent) || (object !== undefined && !isBookIndex(object))) return null;
    const value = object === undefined ? this.handle.bookInterest(agent, title) : this.handle.bookInterestAt(agent, object, action ?? '', title);
    if (value === undefined) return null;
    if (!Number.isFinite(value) || value < 0) throw new Error('Invalid book interest.');
    return value;
  }
  readingAvailableTitles(agent: number, object: number, action: string): readonly string[] {
    return isBookIndex(agent) && isBookIndex(object) ? this.handle.readingAvailableTitles(agent, object, action) : [];
  }
  readingProgress(agent: number, title: string) { return isBookIndex(agent) ? decodeBookMemory(this.handle.readingProgress(agent, title)) : null; }
  readingStatusOf(agent: number): string | null { return isBookIndex(agent) ? this.handle.readingStatusOf(agent) || null : null; }
  private readonly readOrderFailureCause?: (sequence: string) => string;

  constructor(
    private readonly handle: SimHandle,
    private readonly memory: WebAssembly.Memory,
  ) {
    const getter = (handle as SimHandle & {
      order_failure_cause?: (sequence: string) => string;
    }).order_failure_cause;
    if (typeof getter === 'function') this.readOrderFailureCause = getter.bind(handle);
  }

  placementPreview(object: number, x: number, y: number, facing: number): PlacementPreview {
    return previewOf(this.handle.placement_preview(object, x, y, facing));
  }

  /** Every object for sale, in content order - [BM-shell]. */
  catalogue(): CatalogueItem[] {
    const words = this.handle.catalogue();
    const needs = this.handle.catalogue_needs();
    const details = this.handle.catalogue_details();
    const names = this.handle.catalogue_names();
    if (words.length !== names.length * 4 || needs.length !== names.length || details.length !== names.length * 2) throw new Error('Malformed furniture catalogue.');
    return names.map((name, row) => {
      const model = this.modelFacts().find(model => model.definition === words[row * 4]);
      if (!model || model.typeLabel !== name || (details[row * 2] && details[row * 2] !== model.modelName)) throw new Error('Furniture model identities are misaligned.');
      return ({
      definition: words[row * 4], name, price: words[row * 4 + 1],
      model,
      facings: words[row * 4 + 2], baseFacing: words[row * 4 + 3], needs: needs[row],
      ...(details[row * 2] ? { details: { modelName: details[row * 2], description: details[row * 2 + 1] } } : {}),
    }); });
  }

  /** The ghost for an object not yet bought; the same shape as `placementPreview`. Never writes. */
  purchasePreview(definition: number, x: number, y: number, facing: number): PlacementPreview {
    return previewOf(this.handle.purchase_preview(definition, x, y, facing));
  }

  /** Whether the object carrying `object` would sell, and for how much. Never writes. */
  salePreview(object: number): SalePreview {
    const values = this.handle.sale_preview(object);
    return { reason: placementReason(values[0]), payout: values[1] };
  }

  /** Queue acceptance only; read the outcome from `lastSaleResult`. */
  sellObject(object: number): boolean {
    return this.handle.sell_object(object);
  }

  lastSaleResult(): SaleResult | null {
    const values = this.handle.last_sale_result();
    return values.length === 0 ? null
      : { object: values[0], reason: placementReason(values[1]), payout: values[2] };
  }

  /** The colourway names, in content order; the first is the art as drawn ([RC-ui]). */
  colourwayNames(): string[] {
    return this.handle.colourway_names();
  }

  /**
   * The house's `[width, height]` from the lot's north-west corner; every
   * other tile is yard ([OS-yard] in `docs/specs/2026-09-22-the-outside.md`).
   */
  worldSurfaces(): Uint8Array { return this.handle.world_surfaces(); }

  houseSize(): [number, number] {
    const [width, height] = this.handle.house_size();
    return [width, height];
  }

  /**
   * `[x, y]` of the house's north-west tile: the grid's origin until land is
   * bought behind or beside the house (land expansion, issue 254).
   */
  houseOrigin(): [number, number] {
    const [x, y] = this.handle.house_origin();
    return [x, y];
  }

  /** The strip on `side` (0 behind the house, 1 left, 2 right) as the simulation prices it, or null for an unknown side. */
  landQuote(side: number): LandQuote | null {
    const values = this.handle.land_quote(side);
    if (values.length < 6 || side < 0 || side > 2) return null;
    return { side: side as 0 | 1 | 2, length: values[0], depth: values[1], area: values[2],
      priceCents: values[3], remainingCents: values[4], affordable: values[5] === 1 };
  }

  /** Queue acceptance only; read the outcome from `lastLandResult`. */
  buyLand(side: number): boolean {
    return this.handle.buy_land(side);
  }

  lastLandResult(): LandResult | null {
    const values = this.handle.last_land_result();
    return values.length === 0 ? null : { side: values[0], reason: values[1], chargedCents: values[2] };
  }

  /** `[hue, strength, lightness]` a yard tile's floor art is drawn under ([OS-yard]). */
  yardLook(): [number, number, number] {
    const [hue, strength, lightness] = this.handle.yard_look();
    return [hue, strength, lightness];
  }

  /**
   * The street's column, where commutes end, or null when the front door has
   * no yard beyond it ([OS-street] in `docs/specs/2026-09-22-the-outside.md`).
   */
  streetColumn(): number | null {
    const column = this.handle.street_column();
    return column < 0 ? null : column;
  }

  /** `[hue, strength, lightness]` a street tile's floor art is drawn under ([OS-street]). */
  streetLook(): [number, number, number] {
    const [hue, strength, lightness] = this.handle.street_look();
    return [hue, strength, lightness];
  }

  /**
   * `[hue, strength, lightness]` per colourway, flattened, for the shader
   * ([RC-shift]). Content, so read once and kept: the frame asks every frame
   * and must not allocate ([D11]).
   */
  colourwayShifts(): Float32Array {
    this.shifts ??= this.handle.colourway_shifts();
    return this.shifts;
  }
  private shifts: Float32Array | undefined;

  /** The colourway a placed object is drawn in, or null when nothing placed carries `object`. */
  objectColourway(object: number): number | null {
    const colourway = this.handle.object_colourway(object);
    return colourway === 0xffffffff ? null : colourway;
  }

  /** Queue acceptance only; read the outcome from `lastColourwayResult`. */
  setColourway(object: number, colourway: number): boolean {
    return this.handle.set_colourway(object, colourway);
  }

  lastColourwayResult(): ColourwayResult | null {
    const values = this.handle.last_colourway_result();
    return values.length === 0 ? null
      : { object: values[0], reason: placementReason(values[1]), colourway: values[2] };
  }

  /** A purchase drawn in a colourway ([RC-slice-buy]); read the outcome from `lastPurchaseResult`. */
  buyObjectInColourway(definition: number, x: number, y: number, facing: number,
    colourway: number): boolean {
    return this.handle.buy_object_in_colourway(definition, x, y, facing, colourway);
  }

  /** Queue acceptance only; read the outcome from `lastPurchaseResult`. */
  buyObject(definition: number, x: number, y: number, facing: number): boolean {
    return this.handle.buy_object(definition, x, y, facing);
  }

  lastPurchaseResult(): PurchaseResult | null {
    const values = this.handle.last_purchase_result();
    return values.length === 0 ? null : { definition: values[0], x: values[1], y: values[2],
      facing: values[3], reason: placementReason(values[4]),
      object: values[5] === 0xffffffff ? null : values[5] };
  }

  placeObject(object: number, x: number, y: number, facing: number): boolean {
    return this.handle.place_object(object, x, y, facing);
  }

  objectFacing(object: number): number | null {
    return this.handle.object_facing(object) ?? null;
  }

  objectFacingMask(object: number): number {
    return this.handle.object_facing_mask(object);
  }

  lotRevision(): number {
    return Number(this.handle.lot_revision());
  }

  /** Axis 0 vertical, 1 horizontal; state 0 open, 1 wall, 2 doorway. Never writes. */
  wallEditPreview(axis: number, x: number, y: number, state: number): WallEditPreview {
    const code = this.handle.wall_edit_preview(axis, x, y, state);
    return { valid: code === 0, reason: wallReason(code, state), code };
  }

  /** Queue acceptance only; read the outcome from `lastWallEditResult`. */
  setWallEdge(axis: number, x: number, y: number, state: number): boolean {
    return this.handle.set_wall_edge(axis, x, y, state);
  }

  lastWallEditResult(): { axis: number; x: number; y: number; state: number;
    reason: string | null } | null {
    const values = this.handle.last_wall_edit_result();
    return values.length === 0 ? null : { axis: values[0], x: values[1], y: values[2],
      state: values[3], reason: wallReason(values[4], values[3]) };
  }

  /** Corners `[x0, y0, x1, y1]`, doorway or null. Never writes. */
  roomEditPreview(corners: readonly number[], doorway: EdgeLine | null): RoomPreview {
    const [code, changes] = this.handle.room_edit_preview(new Float64Array(corners), roomDoorway(doorway));
    return { valid: code === 0, reason: roomReason(code), code, changes: changes === 1 };
  }

  /** Queue acceptance only; read the outcome from `lastRoomResult`. */
  buildRoom(corners: readonly number[], doorway: EdgeLine | null): boolean {
    return this.handle.build_room(new Float64Array(corners), roomDoorway(doorway));
  }

  lastRoomResult(): RoomResult | null {
    const values = this.handle.last_room_result();
    if (values.length === 0) return null;
    return {
      corners: [values[0], values[1], values[2], values[3]],
      reason: roomReason(values[4]),
      code: values[4],
      doorway: values.length === 8 ? { axis: values[5] === 1 ? 1 : 0, x: values[6], y: values[7] } : null,
    };
  }

  lastPlacementResult(): { object: number; reason: string | null } | null {
    const values = this.handle.last_placement_result();
    return values.length === 0 ? null : { object: values[0], reason: placementReason(values[1]) };
  }

  tick(): void {
    this.handle.tick();
    this.drainedCommands++;
  }

  /** Applies queued input while paused without advancing simulation time. */
  flushCommands(): void {
    this.handle.flush_commands();
    this.drainedCommands++;
  }

  /**
   * Returns and clears orders rejected at the per-sim intent cap by the
   * authoritative simulation drain.
   */
  takeIntentCapacityRejections(): number {
    return this.handle.take_intent_capacity_rejections();
  }

  /**
   * Returns and clears the number of orders a front-placed order pushed
   * off the back of a full queue: the order last in line, whether it was
   * waiting or being carried out. The new order was accepted; an older one
   * fell off.
   */
  takeIntentDisplacements(): number {
    return this.handle.take_intent_displacements();
  }

  /** Current fixed-step tick, converted from wasm-bindgen's u64 BigInt. */
  clockTick(): number {
    const tick = this.handle.sim_tick();
    const value = Number(tick);
    return Number.isSafeInteger(value) ? value : Number.MAX_SAFE_INTEGER;
  }

  /** Authored ticks per day, so the shell never hardcodes the calendar. */
  dayTicks(): number {
    return this.handle.day_ticks();
  }

  /**
   * The weekday of the current tick, 0 (Monday) to 6 (Sunday), as the
   * simulation works it out. The shell never derives one from the day
   * number, because only the simulation knows which weekday day 1 is.
   */
  weekdayIndex(): number {
    return this.handle.weekday_index();
  }

  /**
   * The season of the current tick, 0 (Spring) to 3 (Winter), as the
   * simulation works it out ([SEA-year] in `docs/specs/2026-10-17-seasons.md`).
   * Like the weekday, the shell never derives one from the day number.
   */
  seasonIndex(): number {
    return this.handle.season_index();
  }

  /**
   * The yard grass's `[hue, strength, lightness]` change in each season,
   * flattened, Spring first ([SEA-yard]). Content, so read once and kept.
   */
  seasonYardLooks(): Float32Array {
    return Float32Array.from(this.handle.season_yard_looks());
  }

  private weatherConfig: WeatherTuning | null | undefined;
  weatherTuning(): WeatherTuning | null {
    if (this.weatherConfig !== undefined) return this.weatherConfig;
    const row = this.handle.weather_tuning();
    if (!row.length) return this.weatherConfig = null;
    if (row.length !== 10 || row.some(value => !Number.isFinite(value))) {
      throw new Error('Malformed weather content.');
    }
    return this.weatherConfig = { seed: row[0], chance: Array.from(row.slice(1, 5)), eventHours: row[5],
      earliestHour: row[6], latestHour: row[7], leafHours: row[8], fallMinutes: row[9] };
  }

  /**
   * Versioned simulation bytes for browser-owned storage. Throws
   * `SaveRefusedError` when the simulation refuses to save, which it reports
   * as an empty array; no caller can store that as a save.
   */
  saveBytes(): Uint8Array {
    const bytes = this.handle.save_bytes();
    if (bytes.length === 0) throw new SaveRefusedError();
    return bytes;
  }

  // The admin panel ([AP-wasm] in docs/specs/2026-11-20-admin-panel.md).
  // Every read names a person by SimId and returns a copy.

  /** Opens the panel's session; anything but `ok` leaves it closed. */
  adminBegin(): AdminBeginResult { return decodeAdminBegin(this.handle.admin_begin()); }
  /** Closes the session. Every change applied stays in the world. */
  adminEnd(): void { this.handle.admin_end(); }
  /** Applies one change and drains it in the same call; the queue is empty after. */
  adminApply(change: AdminChange): AdminApplyResult {
    return decodeAdminApply(this.handle.admin_apply(encodeAdminChange(change)));
  }
  /** Steps back one change. After `ok` the world was rebuilt, so every entity-keyed cache is stale. */
  adminUndo(): AdminUndoResult { return decodeAdminUndo(this.handle.admin_undo()); }
  /** How many changes Undo can step back through. */
  adminUndoDepth(): number { return this.handle.admin_undo_depth(); }
  /** Whether admin edits left a world that would not load; edits, Undo and saves are refused then. */
  adminBroken(): boolean { return this.handle.admin_broken(); }
  /** Needs, satisfaction and job fields; null for anyone but a living housemate. */
  adminPerson(sim: number): AdminPerson | null {
    return isU32(sim) ? decodeAdminPerson(this.handle.admin_person(sim)) : null;
  }
  adminRepetition(sim: number): AdminRepetition[] {
    return isU32(sim) ? decodeAdminRepetition(this.handle.admin_repetition(sim)) : [];
  }
  /** One row per moodlet, aligned with `moodSummaryOf` after its overall label. */
  adminMoodlets(sim: number): AdminMoodlet[] {
    return isU32(sim) ? decodeAdminMoodlets(this.handle.admin_moodlets(sim)) : [];
  }
  adminTimers(sim: number): AdminTimer[] {
    return isU32(sim) ? decodeAdminTimers(this.handle.admin_timers(sim)) : [];
  }
  adminBills(): AdminBills { return decodeAdminBills(this.handle.admin_bills()); }
  /** One value per affinity kind in pack order, -1 to 1; empty for anyone but a living housemate. */
  adminAffinities(sim: number): number[] {
    return isU32(sim) ? decodeAdminAffinities(this.handle.admin_affinities(sim)) : [];
  }
  /** Per pack trait, the skill a capability trains, or null. Read once. */
  adminTraitSkills(): (number | null)[] { return decodeAdminTraitSkills(this.handle.admin_trait_skills()); }
  /** Every level of every career path with the row `SetJob` takes. Read once. */
  adminJobOptions(): AdminJobOption[] { return decodeAdminJobOptions(this.handle.admin_job_options()); }
  /** The tuning the panel's ranges and words come from. Read once. */
  adminLimits(): AdminLimits { return decodeAdminLimits(this.handle.admin_limits()); }
  /**
   * The practice that reads back as `level` whole levels and `fraction` of the
   * next in `skill`, or null for an unknown skill, a level past its top or a
   * fraction outside 0 to just under 1.
   */
  skillPracticeFor(skill: number, level: number, fraction: number): number | null {
    if (!isU32(skill) || !isU32(level) || !Number.isFinite(fraction)) return null;
    const practice = this.handle.skill_practice_for(skill, level, fraction);
    return practice < 0 ? null : practice;
  }

  buildActive(): boolean { return this.handle.build_active(); }
  buildDirty(): boolean { return this.handle.build_dirty(); }
  roomsRevision(): bigint { return this.handle.rooms_revision(); }
  beginBuild() { return decodeRoomUnit(this.handle.begin_build()); }
  cancelBuild() { return decodeRoomUnit(this.handle.cancel_build()); }
  endBuild() { return decodeRoomUnit(this.handle.end_build()); }
  discardBuildReview() { return decodeRoomUnit(this.handle.discard_build_review()); }
  takeBuildError() { return decodeBuildError(this.handle.take_build_error()); }
  /** The load rule behind the latest refused Build entry or preparation. */
  buildFailureReport(): BuildFailureReport { return parseBuildFailureReport(this.handle.build_failure_report()); }
  stageRoomName(id: number, name: string) { return decodeRoomUnit(this.handle.stage_room_name(encodeRoomName(id, name))); }
  roomSummaries() { return decodeRoomSummary(this.handle.room_summaries()); }
  private roomContext() { return {width:this.handle.lot_width(),height:this.handle.lot_height()}; }
  roomTiles(id: number) {
    if (!Number.isInteger(id) || id < 0 || id > 0xffffffff) throw new RoomWireError();
    return decodeRoomTiles(this.handle.room_tiles(id),this.roomContext());
  }
  prepareBuildCommit(choices: RoomChoices = EMPTY_ROOM_CHOICES, expected: BuildToken | null = null) {
    return decodeBuildReview(this.handle.prepare_build_commit(encodeRoomChoices(choices,expected)),this.roomContext());
  }
  poolContactRequired(): boolean { return this.handle.pool_contacts_required(); }
  buildPoolContactRequired(token: BuildToken) {
    checkBuildToken(token);
    return decodeRoomBoolean(this.handle.build_pool_contacts_required(token.session, token.revision, token.preparation));
  }
  commitBuildWithAccessAck(token: BuildToken) {
    checkBuildToken(token);
    return decodeRoomUnit(this.handle.commit_build_with_access_ack(token.session,token.revision,token.preparation));
  }
  commitBuild(token: BuildToken) {
    checkBuildToken(token);
    return decodeRoomUnit(this.handle.commit_build(token.session,token.revision,token.preparation));
  }
  private componentAnchor(anchor: Point): void {
    if (!Array.isArray(anchor) || anchor.length !== 2 || anchor.some(n=>!Number.isInteger(n)||n<0||n>0xffffffff)) throw new RoomWireError();
  }
  buildComponentTiles(token: BuildToken, anchor: Point) {
    checkBuildToken(token);this.componentAnchor(anchor);
    return decodeRoomTiles(this.handle.build_component_tiles(token.session,token.revision,token.preparation,...anchor),this.roomContext());
  }
  buildComponentPredecessors(token: BuildToken, anchor: Point) {
    checkBuildToken(token);this.componentAnchor(anchor);
    return decodeRoomPredecessors(this.handle.build_component_predecessors(token.session,token.revision,token.preparation,...anchor));
  }

  /** Atomic restore. Rejected bytes leave the running simulation untouched. */
  loadBytes(bytes: Uint8Array): boolean {
    const loaded = this.handle.load_bytes(bytes);
    if (loaded) { this.modelsCache = null; this.titlesCache = null; }
    return loaded;
  }

  get count(): number {
    return this.handle.entity_count();
  }

  /**
   * Current displayed world positions. An exact authored action may project a
   * row onto an object socket while the simulation position stays on its
   * pathing tile, so every presentation consumer must use this column.
   */
  positions(): Float32Array {
    return new Float32Array(
      this.memory.buffer,
      this.handle.positions_ptr(),
      this.count * 2,
    );
  }

  prevPositions(): Float32Array {
    return new Float32Array(
      this.memory.buffer,
      this.handle.prev_positions_ptr(),
      this.count * 2,
    );
  }

  kinds(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.kinds_ptr(),
      this.count,
    );
  }

  /** Stable authored Sim id per row, or u32::MAX for non-household rows. */
  simIds(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.sim_ids_ptr(),
      this.count,
    );
  }

  /**
   * Compiled footprint width in lot tiles for each render row.
   * Re-create the view on every call because a sync may move the Rust vector
   * and WASM memory growth detaches the previous `ArrayBuffer`.
   */
  footprintWidths(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.footprint_widths_ptr(),
      this.count,
    );
  }

  /** Compiled footprint depth in lot tiles. Same lifetime as widths. */
  footprintDepths(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.footprint_depths_ptr(),
      this.count,
    );
  }

  /**
   * What each row is carrying, as pack item-kind indices with a
   * u32::MAX empty-hands sentinel - the chain's hands, made visible.
   * Read every frame like every other view; resolve names via
   * `itemKinds`.
   */
  carrying(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.carrying_ptr(),
      this.count,
    );
  }

  dirtyDishes(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.dirty_dishes_ptr(), this.count);
  }

  dirtySettings(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.dirty_settings_ptr(), this.count);
  }

  carriedDishes(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.carried_dishes_ptr(), this.count);
  }

  mealPortions(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.meal_portions_ptr(), this.count);
  }

  /**
   * What each row is DOING, as the activity codes the render buffer
   * documents: 0 none, 1 walking, 2 waiting, 3 eating, 4 talking,
   * 5 sleeping, 6 at work, 7 generic object use, 8 reading, 9 exercising,
   * 10 watching fish. Some activities are text-only rather than indicator
   * bubbles. This zero-copy view is re-created per call for the growth hazard
   * the class doc explains.
   */
  activities(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.activities_ptr(),
      this.count,
    );
  }

  /**
   * Each row's topic value: the topic table row plus one, with bit 16 set for
   * an argument about an everyday activity, or 0 outside a conversation.
   */
  conversationTopics(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.conversation_topics_ptr(), this.count);
  }

  /**
   * The conversation topic table: one row per topic in content order. Fixed
   * by the content pack, so it crosses the boundary once per page.
   */
  conversationTopicTable(): readonly TopicRow[] {
    return this.conversationTopicTableCache ??= parseTopicTable(this.handle.conversation_topic_table());
  }

  conversationPreferences(): Float32Array {
    return new Float32Array(this.memory.buffer, this.handle.conversation_preferences_ptr(), this.count);
  }

  /**
   * The reaction band edges in hundredths, the ones the Log words chats by,
   * so a bubble shows the same reaction. Fixed by the content pack.
   */
  conversationReactionBands(): ReactionBands {
    return this.conversationReactionBandsCache ??= bandsInHundredths(this.activityLogReactionBands());
  }

  /**
   * The presentation body-action category for each row: 0 none; 1 talk;
   * 2 eat; 3 seated read; 4 standing read; 5 walk; 6 exercise; 7 watch fish;
   * 8 sit; 9 sleep.
   *
   * Codes 1 through 4 and 6 through 9 come only from exact validated interaction
   * visuals. Code 5 is the deliberate presentation-derived exception: an
   * Agent whose final activity is walking and whose Path has a next step.
   * Re-create the view on every call for the same memory-growth hazard as
   * every other column.
   */
  visualActions(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.visual_actions_ptr(),
      this.count,
    );
  }
  choreProgress(): Uint32Array {
    return new Uint32Array(this.memory.buffer,this.handle.chore_progress_ptr(),this.count);
  }
  poolPhases(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.pool_phases_ptr(),this.count); }
  poolSlots(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.pool_slots_ptr(),this.count); }
  prevPoolSlots(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_pool_slots_ptr(),this.count); }
  poolElapsed(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.pool_elapsed_ptr(),this.count); }
  prevPoolPhases(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_pool_phases_ptr(),this.count); }
  prevPoolElapsed(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_pool_elapsed_ptr(),this.count); }
  prevPoolExitOrigins(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_pool_exit_origins_ptr(),this.count); }
  prevPoolTargets(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_pool_targets_ptr(),this.count); }
  poolExitTicks(): number {
    const handle=this.handle as typeof this.handle&{pool_exit_ticks?:()=>number};
    return handle.pool_exit_ticks?.()??20;
  }
  poolExitOrigins(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.pool_exit_origins_ptr(),this.count); }
  bathToys(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.bath_toys_ptr(),this.count); }
  bathElapsed(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.bath_elapsed_ptr(),this.count); }
  prevBathToys(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_bath_toys_ptr(),this.count); }
  prevBathElapsed(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_bath_elapsed_ptr(),this.count); }
  prevBathTargets(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.prev_bath_targets_ptr(),this.count); }


  /** Exact active socket target IDs, never inferred from position or row order. */
  interactionTargets(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.interaction_targets_ptr(),
      this.count,
    );
  }

  /** Actual plate support for running seated meals, or 0xffffffff. */
  mealTables(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.meal_tables_ptr(), this.count);
  }

  /** Exact bed IDs for running sleep-tagged place ownership, or 0xffffffff. */
  sleepingBeds(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.sleeping_beds_ptr(), this.count);
  }

  /** Places within sleepingBeds; 0xffffffff means absent. Refresh after sync or memory growth. */
  sleepingPlaces(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.sleeping_places_ptr(), this.count);
  }

  private readonly presentationViews = new Map<string, Uint32Array | Float32Array>();

  private presentationU32(name: string, pointer: number, count = this.count): Uint32Array {
    const old = this.presentationViews.get(name);
    if (old instanceof Uint32Array && old.buffer === this.memory.buffer
        && old.byteOffset === pointer && old.length === count) return old;
    const view = new Uint32Array(this.memory.buffer, pointer, count);
    this.presentationViews.set(name, view);
    return view;
  }

  seatedFurniture(): Uint32Array { return this.presentationU32('seatedFurniture', this.handle.seated_furniture_ptr()); }
  seatedPlaces(): Uint32Array { return this.presentationU32('seatedPlaces', this.handle.seated_places_ptr()); }
  seatedWhole(): Uint32Array { return this.presentationU32('seatedWhole', this.handle.seated_whole_ptr()); }
  carriedBooks(): Uint32Array { return this.presentationU32('carriedBooks', this.handle.carriedBooksPtr()); }
  readingStages(): Uint32Array { return this.presentationU32('readingStages', this.handle.readingStagesPtr()); }
  readingCopies(): Uint32Array { return this.presentationU32('readingCopies', this.handle.reading_copies_ptr()); }
  readingSeats(): Uint32Array { return this.presentationU32('readingSeats', this.handle.readingSeatsPtr()); }
  readingHomeShelves(): Uint32Array { return this.presentationU32('readingHomeShelves', this.handle.reading_home_shelves_ptr()); }
  readingHomeSlots(): Uint32Array { return this.presentationU32('readingHomeSlots', this.handle.reading_home_slots_ptr()); }
  readingReachRemaining(): Uint32Array { return this.presentationU32('readingReachRemaining', this.handle.reading_reach_remaining_ptr()); }
  readingReachTotals(): Uint32Array { return this.presentationU32('readingReachTotals', this.handle.reading_reach_totals_ptr()); }
  shelfBookOffsets(): Uint32Array { return this.presentationU32('shelfBookOffsets', this.handle.shelfBookOffsetsPtr()); }
  shelfBookCounts(): Uint32Array { return this.presentationU32('shelfBookCounts', this.handle.shelfBookCountsPtr()); }
  shelfBookMasks(): Uint32Array {
    return this.presentationU32('shelfBookMasks', this.handle.shelfBookMasksPtr(), this.handle.shelfBookMaskCount());
  }
  get droppedBookCount(): number { return this.handle.droppedBookCount(); }
  droppedBookIds(): Uint32Array {
    return this.presentationU32('droppedBookIds', this.handle.droppedBookIdsPtr(), this.droppedBookCount);
  }
  droppedBookPositions(): Float32Array {
    const pointer = this.handle.droppedBookPositionsPtr(), count = this.droppedBookCount * 2;
    const old = this.presentationViews.get('droppedBookPositions');
    if (old instanceof Float32Array && old.buffer === this.memory.buffer
        && old.byteOffset === pointer && old.length === count) return old;
    const view = new Float32Array(this.memory.buffer, pointer, count);
    this.presentationViews.set('droppedBookPositions', view);
    return view;
  }

  private readonly modelSeatIdsCache = new Map<string, readonly string[]>();
  modelSeatIds(model: string): readonly string[] {
    let ids = this.modelSeatIdsCache.get(model);
    if (!ids) { ids = this.handle.model_seat_ids(model); this.modelSeatIdsCache.set(model, ids); }
    return ids;
  }

  /**
   * Authored object-sound action per row: 0 none, 1 shower water,
   * 2 stove cooking, 3 sink water. These codes describe current semantic state, not a cue
   * filename or a guess from the visible body pose.
   */
  soundActions(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.sound_actions_ptr(),
      this.count,
    );
  }

  get completionSoundCount(): number { return this.handle.completion_sound_count(); }

  completionSounds(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.completion_sounds_ptr(), this.completionSoundCount * 2);
  }

  clearCompletionSounds(): void { this.handle.clear_completion_sounds(); }

  private activityLogLabelsCache: string[] | null = null;
  private conversationTopicTableCache: TopicRow[] | null = null;
  private conversationReactionBandsCache: ReactionBands | null = null;
  private activityLogTopicRowsCache: Uint32Array | null = null;

  /**
   * Moves every staged activity log record into `into`, a ring of
   * 12-word records, starting at record slot `at` and wrapping to slot 0 at
   * its end, and returns the record count ([AL-bridge]). Consuming: the
   * simulation forgets what it hands over.
   *
   * The view over the export buffer is built after the take and copied
   * word by word before this returns, so no later boundary call (a label
   * string, a name) can detach it mid-copy (lesson L72). The copy builds
   * one view object and nothing else.
   */
  takeActivityLog(into: Uint32Array, at: number): number {
    const count = this.handle.activity_log_take();
    if (count === 0) return 0;
    const words = count * ACTIVITY_LOG_RECORD_WORDS;
    const slots = Math.floor(into.length / ACTIVITY_LOG_RECORD_WORDS);
    if (count > slots || !Number.isInteger(at) || at < 0 || at >= slots) {
      throw new Error('Activity log records do not fit the destination.');
    }
    const view = new Uint32Array(this.memory.buffer, this.handle.activity_log_ptr(), words);
    const length = slots * ACTIVITY_LOG_RECORD_WORDS;
    let target = at * ACTIVITY_LOG_RECORD_WORDS;
    for (let word = 0; word < words; word++) {
      into[target] = view[word];
      target = target + 1 === length ? 0 : target + 1;
    }
    return count;
  }

  /**
   * The strings record `label` and `label2` words index. Fixed by the
   * content pack, so it crosses the boundary once per page.
   */
  activityLogLabels(): readonly string[] {
    return this.activityLogLabelsCache ??= this.handle.activity_log_labels().split('\n');
  }

  /**
   * For each `activityLogLabels` entry, the topic value it names (the same
   * value the topic column carries), or 0 for a label that is not a topic
   * tag. Fixed by the content pack, so it crosses the boundary once per page.
   */
  activityLogTopicRows(): Uint32Array {
    return this.activityLogTopicRowsCache ??= this.handle.activity_log_topic_rows();
  }

  /** Records lost to a full staging ring before a take. Diagnostic only. */
  activityLogDropped(): number { return this.handle.activity_log_dropped(); }

  /** Turns emission off for the disabled baseline, `?activitylog=0`. */
  setActivityLogEnabled(on: boolean): void { this.handle.set_activity_log_enabled(on); }

  /**
   * The Likes and dislikes band edges that turn a topic preference, from
   * -1 to 1, into a reaction word ([AL-numbers]).
   */
  activityLogReactionBands(): { loves: number; likes: number } {
    const [loves, likes] = this.handle.activity_log_reaction_bands();
    if (!(likes > 0 && likes < loves && loves <= 1)) throw new Error('Invalid reaction bands.');
    return { loves, likes };
  }

  /**
   * Exact placed-object entity index that owns each sound action, or u32::MAX.
   * Multiple Sims may therefore observe one source without starting duplicate
   * loops. Re-create this view after every fixed tick and memory growth.
   */
  soundSources(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.sound_sources_ptr(),
      this.count,
    );
  }

  /**
   * The voice clip each row's conversation plays first, or u32::MAX when the
   * row is not in one. Both talkers carry the pair and the same instance
   * identity. Re-create this view after every fixed tick and memory growth.
   */
  voiceFirsts(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.voice_firsts_ptr(),
      this.count,
    );
  }

  /** The clip played when the first ends, or u32::MAX. Same rules. */
  voiceSeconds(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.voice_seconds_ptr(),
      this.count,
    );
  }

  /** Initiator's stable Sim ID on both participants, or u32::MAX when absent. */
  conversationOwners(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.conversation_owners_ptr(),
      this.count,
    );
  }

  /** Low word of the exact completion token; re-read after every fixed tick. */
  conversationEndLows(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.conversation_end_lows_ptr(),
      this.count,
    );
  }

  /** High word kept separate to avoid JavaScript number rounding. */
  conversationEndHighs(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.conversation_end_highs_ptr(),
      this.count,
    );
  }

  /**
   * One id per voice clip, in the index order the columns above use.
   *
   * Read once at start-up, not per frame: it allocates a string per clip,
   * which is exactly why the per-row data stays numeric.
   */
  voiceClipIds(): string[] {
    return this.handle.voice_clip_ids();
  }

  /**
   * The lot-axis direction in which each presentation body action faces:
   * 0 none, 1 positive x, 2 negative x, 3 positive y, 4 negative y.
   */
  facings(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.facings_ptr(),
      this.count,
    );
  }

  /** Current activity code for one live entity, resolved through the row map. */
  activityOf(entityIndex: number): number | null {
    if (!isU32(entityIndex)) return null;
    const ids = this.ids();
    const activities = this.activities();
    for (let row = 0; row < this.count; row++) {
      if (ids[row] === entityIndex) return activities[row] ?? null;
    }
    return null;
  }

  /**
   * The atlas sprite index for each entity, resolved from content when
   * the pack was compiled.
   *
   * Same three-part re-read rule as every accessor here; see the class
   * comment. Nothing in TypeScript decides what an object looks like,
   * which is why this is a view over simulation memory rather than a
   * lookup table on this side.
   */
  sprites(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.sprites_ptr(),
      this.count,
    );
  }

  /** Each row's colourway, 0 for the art as drawn ([RC-render]). */
  colourways(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.colourways_ptr(),
      this.count,
    );
  }

  /** Optional object layer that must draw in front of a socket-projected sim. */
  foregroundSprites(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.foreground_sprites_ptr(),
      this.count,
    );
  }

  get portalCount(): number { return this.handle.portal_count(); }

  portals(): this { return this; }

  portalPositions(): Float32Array {
    return new Float32Array(this.memory.buffer, this.handle.portal_positions_ptr(), this.portalCount * 2);
  }

  portalFrames(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.portal_frames_ptr(), this.portalCount);
  }

  portalDepthOffsets(): Float32Array {
    return new Float32Array(this.memory.buffer, this.handle.portal_depth_offsets_ptr(), this.portalCount);
  }

  portalLeaves(reducedMotion: boolean): Uint32Array {
    return new Uint32Array(this.memory.buffer, reducedMotion
      ? this.handle.portal_reduced_leaves_ptr() : this.handle.portal_leaves_ptr(), this.portalCount);
  }

  portalStates(): Uint32Array {
    return new Uint32Array(this.memory.buffer, this.handle.portal_states_ptr(), this.portalCount);
  }

  portalOpenness(): Float32Array {
    return new Float32Array(this.memory.buffer, this.handle.portal_openness_ptr(), this.portalCount);
  }

  portalPreviousOpenness(): Float32Array {
    return new Float32Array(this.memory.buffer, this.handle.portal_previous_openness_ptr(), this.portalCount);
  }

  /** The tile across each portal row's line, `[x, y]` pairs. */
  portalFarSides(): Float32Array {
    return new Float32Array(this.memory.buffer, this.handle.portal_far_sides_ptr(), this.portalCount * 2);
  }

  /**
   * The raw entity index standing in each row.
   *
   * **A row number is not an entity index.** Rows are sorted by entity
   * index, so a row is that entity's rank among the live ones. The two
   * agree exactly while indices run 0..count with no gaps, which is every
   * world the game can currently produce - and that is precisely why this
   * exists rather than being assumed. Picking reads a row and then has to
   * name that entity in a `select` or `useObject` command; passing the row
   * number works right up until the first despawn leaves a hole, after
   * which clicks quietly resolve to the wrong entity.
   *
   * Same three-part re-read rule as every accessor here; see the class
   * comment.
   */
  ids(): Uint32Array {
    return new Uint32Array(
      this.memory.buffer,
      this.handle.ids_ptr(),
      this.count,
    );
  }

  /**
   * Every impassable tile inside the lot, interleaved `[x, y, ...]`.
   *
   * A **copy**, not a view, and called once at load: the renderer keeps
   * the result for the session, so a zero-copy view would have to
   * survive every later reallocation of WASM memory for no benefit. It
   * is also not per-frame data, so [D11] has nothing to say about it.
   */
  wallTiles(): Uint32Array {
    return this.handle.wall_tiles();
  }

  /**
   * Vertical doorway lines that hold a door, `[x, y]` pairs, sorted
   * ([DR-derived]). Empty for a cell-wall house, or a lot with no front door
   * whose art fits a vertical line.
   */
  interiorDoorLines(): Uint32Array {
    return this.handle.interior_door_lines();
  }

  interiorHorizontalDoorLines(): Uint32Array {
    return this.handle.interior_horizontal_door_lines();
  }

  /**
   * The lines that are windows, three words each: axis (0 vertical), x, y
   * ([WN-state] in `docs/specs/2026-09-22-windows.md`). Separate from
   * `wallEdges` so a window can never be read as a doorway.
   */
  windowLines(): Uint32Array {
    return this.handle.window_lines();
  }

  /** Canonical window descriptors: axis, x, y, public model ID. */
  windowPlacements(): Uint32Array {
    return this.handle.window_placements();
  }

  windowCatalogue(): readonly WindowDefinition[] {
    return decodeWindowCatalogue(this.handle.window_catalogue(), this.handle.window_catalogue_names());
  }

  windowEditPreview(axis: number, x: number, y: number, model: number): WindowEditPreview {
    return decodeWindowPreview(this.handle.window_edit_preview(axis, x, y, model));
  }

  windowRemovalPreview(axis: number, x: number, y: number): WindowEditPreview {
    return decodeWindowPreview(this.handle.window_removal_preview(axis, x, y));
  }

  /** Queue acceptance only; null result means pending until tick or flushCommands. */
  fitWindow(axis: number, x: number, y: number, model: number): boolean {
    return this.handle.fit_window(axis, x, y, model);
  }

  removeWindow(axis: number, x: number, y: number): boolean {
    return this.handle.remove_window(axis, x, y);
  }

  /** Read-only. A newly accepted window command clears the previous result. */
  lastWindowEditResult(): { reason: number } | null {
    const values = this.handle.last_window_edit_result();
    return values.length === 0 ? null : { reason: values[0] };
  }

  /**
   * The floor coverings the player may choose, in content order
   * ([FL-content] in `docs/specs/2026-09-22-floors.md`). A covering's id is
   * its place here counted from 1; 0 is no covering at all.
   */
  coveringNames(): string[] {
    return this.handle.covering_names();
  }

  /**
   * Three words per family tie: the lower SimId, the higher, and the
   * relation the lower one is to the higher ([FM-save] in
   * `docs/specs/2026-09-22-family.md`). SimIds, not entity indices, so a
   * tie never follows a reused slot ([FM-identity]).
   */
  deathEnabled(): boolean { return this.handle.death_enabled(); }

  setDeathEnabled(enabled: boolean): boolean { return this.handle.set_death_enabled(enabled); }

  deathWarning(index: number): string { return this.handle.death_warning(index); }

  /** Whether colds and flu can begin (issue 380). */
  commonIllnessEnabled(): boolean { return this.handle.common_illness_enabled(); }

  /** Stages the common illness setting; true means it was queued, and the drain applies it. */
  setCommonIllnessEnabled(enabled: boolean): boolean { return this.handle.set_common_illness_enabled(enabled); }

  /**
   * A living housemate's illness: the kind code, whole days since it began
   * (0 on the first day) and its stage; null when they are well or are not
   * a living housemate.
   */
  illnessOf(entityIndex: number): IllnessStatus | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.illness_of(entityIndex);
    if (values.length !== 3 || !isU32(values[0]) || !isU32(values[1])) return null;
    const stage = ILLNESS_STAGES[values[2]];
    if (stage === undefined) return null;
    return { kind: values[0], daysSoFar: values[1], stage };
  }

  /** The label of the housemate's illness, such as "Flu", or '' when they are well. */
  illnessLabelOf(entityIndex: number): string {
    if (!isU32(entityIndex)) return '';
    return this.handle.illness_label_of(entityIndex);
  }

  /**
   * The content label of the illness kind with code `kind`, such as "Flu"
   * (`illness_kind_label`), for the sick-day lines that name the illness
   * after it has ended, including after a load. Null for a code no kind has.
   */
  illnessKindLabel(kind: number): string | null {
    if (!isU32(kind)) return null;
    const label = this.handle.illness_kind_label(kind);
    return label === '' ? null : label;
  }

  /** The worker's sick day, or null with none, for anything but a living person, or an unusable answer. */
  sickDayOf(entityIndex: number): SickDayStatus | null {
    if (!isU32(entityIndex)) return null;
    const values = Array.from(this.handle.sick_day_of(entityIndex));
    if (values.length !== 4) return null;
    const [code, first, second, kind] = values;
    if (!isU32(kind)) return null;
    if (code === 1) {
      return isTick(first) && isTick(second) && second > first
        ? { state: 'home', startTick: first, endTick: second, kind } : null;
    }
    if (code === 2) {
      const usable = Number.isFinite(first) && Number.isFinite(second) && first >= 0 && first <= second;
      return usable ? { state: 'settled', score: first, base: second, kind } : null;
    }
    return null;
  }

  /**
   * The flu as the simulation would start it for the housemate at `entityIndex`
   * now (`flu_start_of`): the code of the one kind the content marks
   * `admin_give`, and a length in whole days drawn as a rolled onset's would
   * be, from the saved stream's digest, the kind's code, the minute and the
   * housemate's id, so it reads the same within a minute and in a replay. The
   * admin panel's Give the flu button sends `StartIllness` with these and the
   * housemate's `SimId`. Null for anything but a living housemate, with no kind
   * to give, while that kind's class is switched off, or for an unusable answer.
   */
  fluStartOf(entityIndex: number): { readonly kind: number; readonly lengthDays: number } | null {
    if (!isU32(entityIndex)) return null;
    const values = Array.from(this.handle.flu_start_of(entityIndex));
    if (values.length !== 2) return null;
    const [kind, lengthDays] = values;
    return isU32(kind) && isU32(lengthDays) && lengthDays > 0 ? { kind, lengthDays } : null;
  }

  /**
   * What sending the worker at `entityIndex` to work now would come to while
   * they are kept home sick (`go_to_work_estimate_of`), every figure worked
   * out by the simulation's own rules: `arrivalTick`, the tick they would
   * clock in (while on the way, the tick they are expected to); `payCents`,
   * the shift's pay for the minutes from then to the end; `latePoints`, the
   * whole points arriving then takes off the shift's score; and
   * `stayHomePoints`, the whole points staying home takes off. The walk is the
   * movement system's own minute by minute, at the worker's pace; it leaves out
   * a wait at a doorway another housemate holds and a climb out of the pool
   * first. The points come off the shift's score as it reads now, and the
   * settlement reads it again at the end, so they can differ when the
   * worker's mood changes over the shift. Null without a sick day for a shift
   * still open, for anything but a living housemate, or for an unusable
   * answer. One call costs a route search and a replay of the walk, so read it
   * at most once a game minute.
   */
  goToWorkEstimateOf(entityIndex: number): GoToWorkEstimate | null {
    if (!isU32(entityIndex)) return null;
    const values = Array.from(this.handle.go_to_work_estimate_of(entityIndex));
    if (values.length !== 4) return null;
    const [arrivalTick, payCents, latePoints, stayHomePoints] = values;
    const usable = isTick(arrivalTick) && isTick(payCents) && isU32(latePoints) && isU32(stayHomePoints);
    return usable ? { arrivalTick, payCents, latePoints, stayHomePoints } : null;
  }

  familyTies(): Uint32Array {
    return this.handle.family_ties();
  }

  /**
   * Records a tie between the sims at two entity indices, or takes one away
   * with `NO_RELATION` ([FM-tie]). The simulation stores it on their SimIds.
   */
  setFamilyTie(who: number, to: number, relation: number): boolean {
    return this.handle.set_family_tie(who, to, relation);
  }

  /** Each covering's colour shift, three numbers each ([FL-draw]). */
  coveringLooks(): Float32Array {
    return this.handle.covering_looks();
  }

  /** Three words per painted tile: x, y, covering ([FL-save]). */
  floorTiles(): Uint32Array {
    return this.handle.floor_tiles();
  }

  /** The refusal code laying this covering would get, zero when it would apply. */
  floorEditPreview(x: number, y: number, covering: number): number {
    return this.handle.floor_edit_preview(x, y, covering);
  }

  /** Stages laying a covering on a tile, or 0 to take one away ([FL-command]). */
  setFloor(x: number, y: number, covering: number): boolean {
    return this.handle.set_floor(x, y, covering);
  }

  /** The last floor change a drain handled, or null before the first. */
  lastFloorEditResult(): { x: number; y: number; covering: number; reason: number } | null {
    const row = this.handle.last_floor_edit_result();
    return row.length === 4
      ? { x: row[0], y: row[1], covering: row[2], reason: row[3] }
      : null;
  }

  /** Undefined is legacy architecture; an empty array is an open edge layout. */
  wallEdges(): Uint32Array | undefined {
    return this.handle.wall_layout_kind() === 1 ? this.handle.wall_edges() : undefined;
  }

  /** Edge layouts refuse blocked or off-lot rounded positions; legacy behavior is unchanged. */
  spawnAgent(x: number, y: number, hunger: number): void {
    this.handle.spawn_agent(x, y, hunger);
  }

  /**
   * Places the smart object `contentId` names, and returns whether it
   * was placed. `false` means the id is unknown or, for an edge layout,
   * its footprint spans a solid wall. Doorways remain passable. Spawning
   * does not write occupancy; this is not a furniture-placement editor.
   *
   * The id is checked in Rust rather than here. A string arriving from
   * JavaScript is untrusted input at the FFI boundary, and this class is
   * not the boundary - anything that holds the `SimHandle` can call
   * `spawn_object` directly. The check belongs where the input enters,
   * which is `crates/terri-wasm/src/lib.rs`; see docs/testing-protocol.md
   * rule 8.
   *
   * Worth returning rather than swallowing: an unknown id is a silent
   * no-op otherwise, and [L17] records what a missing smart object costs
   * to diagnose from the rendered picture.
   */
  spawnObject(x: number, y: number, contentId: string): boolean {
    return this.handle.spawn_object(x, y, contentId);
  }

  /**
   * Stages one player command, already encoded as postcard bytes, and
   * returns whether the simulation accepted it.
   *
   * This is the **only** way the shell affects the simulation ([D-2]).
   * Nothing here reaches into the world; a command is data that
   * `drain_commands` applies first in a full tick or alone while paused.
   * Split and batched drains are equivalent for one ordered stream, which
   * keeps replay reproducible, gives the save-file command log something to
   * record, and leaves multiplayer possible - what you would send over a
   * wire is exactly these bytes.
   *
   * Two reasons it returns `false`, and the shell cannot tell them
   * apart on purpose, because the useful response to both is the same:
   * the bytes were malformed, or the staging queue is full. The cap is
   * `max_queued_commands` in `content/tuning.toml`.
   *
   * **The validation is in Rust, not here.** This class is not the
   * boundary - anything holding a `SimHandle` can call
   * `enqueue_command` directly - so the check belongs where the input
   * enters, which is `crates/terri-wasm/src/lib.rs`; see
   * docs/testing-protocol.md rule 8. The methods below encode; they do
   * not vet.
   */
  enqueueCommand(bytes: Uint8Array): boolean {
    return this.handle.enqueue_command(bytes);
  }

  characterCatalog() { return decodeCharacterCatalog(this.handle.character_catalog()); }
  characterSnapshot(sim: number) { return decodeCharacterSnapshot(this.handle.character_snapshot(sim)); }
  characterAppearances() { return decodeCharacterAppearances(this.handle.character_appearances()); }
  characterResults() { return decodeCharacterResults(this.handle.character_results()); }
  appearanceHash(): bigint { return this.handle.appearance_hash(); }
  createCharacter(request: number, draft: CharacterDraftV1): boolean {
    return this.enqueueCommand(encodeCreateCharacter(request, draft));
  }
  editCharacter(request: number, sim: number, patch: CharacterPatchV1): boolean {
    return this.enqueueCommand(encodeEditCharacter(request, sim, patch));
  }

  /**
   * Selects the sim at `entityIndex`, or clears the selection with
   * `null`.
   *
   * The two are genuinely different commands rather than one with a
   * sentinel: an index that no longer resolves leaves the selection
   * alone, because a click on a sim that has just gone away should not
   * deselect the one the player is watching. Only `null` clears.
   *
   * Selection lives in the simulation, not here ([D-5]). Read it back
   * with `selectedIndex`.
   */
  select(entityIndex: number | null): boolean {
    if (entityIndex === null) {
      return this.enqueueCommand(
        new Uint8Array([VARIANT_SELECT, OPTION_NONE]),
      );
    }
    if (!isU32(entityIndex)) return false;
    const bytes = [VARIANT_SELECT, OPTION_SOME];
    pushVarint(bytes, entityIndex);
    return this.enqueueCommand(new Uint8Array(bytes));
  }

  /**
   * Directs `agent` to use one of `object`'s interactions, overriding
   * whatever it had chosen for itself ([D-3]).
   *
   * The first two are raw entity indices, because JavaScript cannot
   * construct the simulation's own entity type. The drain validates both
   * identities and records a failure for a removed target. Returning `true`
   * means the command was queued, not that either entity still exists.
   *
   * `interaction` indexes that object's own interaction list, which is the
   * order `interactionLabels` returns and the order the flyout draws its
   * rows in: row `n` is interaction `n`. A plain click and a ctrl-click
   * both send the object's `defaultInteraction`; a menu row sends its own
   * index.
   *
   * **Required rather than defaulted to 0.** A default would let a caller
   * that forgot the argument compile and silently send the first
   * interaction, which is the exact bug this parameter was added to
   * remove; several shipped objects offer more than one interaction.
   *
   * The browser stages out-of-range indices as well-formed input. Native
   * admission assigns that submission an identity and immediately fails it
   * with an Unknown object action reason, preserving unrelated work. Saved
   * command logs replayed against newer content can contain these indices.
   */
  useObject(agent: number, object: number, interaction: number): boolean {
    return this.enqueueOrder(VARIANT_USE_OBJECT, agent, object, interaction);
  }

  /**
   * The front-placed twin of `useObject`: directs `agent` to use one of
   * `object`'s interactions AHEAD of everything queued, so the sim drops
   * what it is doing for this order and resumes the rest afterwards. What
   * a plain click or a plain menu row sends, per [I-plain-order-goes-first],
   * where `useObject` is the Queue-mode append. `SimCommand::UseObjectFirst`.
   */
  useObjectFirst(agent: number, object: number, interaction: number): boolean {
    return this.enqueueOrder(VARIANT_USE_OBJECT_FIRST, agent, object, interaction);
  }

  dishPiles(): Uint32Array { return this.handle.dish_piles(); }

  floorGrime(): Uint32Array { return new Uint32Array(this.memory.buffer,this.handle.floor_grime_ptr(),this.handle.floor_grime_len()); }
  lotWidth():number{return this.handle.lot_width();}
  surfaceGrime(): Uint32Array {return new Uint32Array(this.memory.buffer,this.handle.surface_grime_ptr(),this.count);}
  binWaste(): Uint32Array {return new Uint32Array(this.memory.buffer,this.handle.bin_waste_ptr(),this.count);}
  choreRows(): Uint32Array {return this.handle.chore_rows();}
  choreHistory(): Uint32Array {return this.handle.chore_history();}
  tableActions(entity:number):Uint32Array{return this.handle.table_action_rows(entity);}
  choreLocation(kind:number,target:number):string{return this.handle.chore_location(kind,target);}
  choreOptions(entity:number): Uint32Array {return this.handle.chore_options(entity);}
  floorChoreAt(x:number,y:number): Uint32Array {return this.handle.floor_chore_at(x,y);}
  choreProfileOf(person:number): Int32Array {return this.handle.chore_profile(person);}
  choreBoardEnabled():boolean{return this.handle.chore_board_enabled();}
  setChoreBoard(enabled:boolean):boolean{return this.handle.set_chore_board(enabled);}
  setChoreProfile(person:number,responsibility:number,preferences:readonly number[]):boolean{return this.handle.set_chore_profile(person,Float64Array.from([responsibility,...preferences]));}
  cleanChore(person:number,kind:number,target:number,first:boolean):boolean {
    return [person,kind,target].every(isU32) && this.stageTypedPlayerOrder([person], () => this.handle.clean_chore(person,kind,target,first));
  }

  cleanDishes(agent: number, surface: number, dishes: readonly number[] | null): boolean {
    return this.stageDishOrder(agent, surface, dishes, false);
  }

  cleanDishesFirst(agent: number, surface: number, dishes: readonly number[] | null): boolean {
    return this.stageDishOrder(agent, surface, dishes, true);
  }

  private stageDishOrder(agent: number, surface: number, dishes: readonly number[] | null, first: boolean): boolean {
    if (!isU32(agent) || !isU32(surface) || (dishes !== null && !dishes.every(isU32))) return false;
    const targets = dishes === null ? undefined : Float64Array.from(dishes);
    return this.stageTypedPlayerOrder([agent], () => this.handle.clean_dishes(agent, surface, targets, first));
  }

  /**
   * Directs `agent` to start social interaction `interaction` (an index
   * into the pack's social vocabulary) with the sim `target`. Field
   * order matches `SimCommand::TalkTo`'s declaration, same discipline
   * as `useObject`; the Rust golden vector carries matching rows.
   */
  talkTo(agent: number, target: number, interaction: number): boolean {
    return this.enqueueOrder(VARIANT_TALK_TO, agent, target, interaction);
  }

  /** `talkTo` placed at the FRONT of the queue; `SimCommand::TalkToFirst`. */
  talkToFirst(agent: number, target: number, interaction: number): boolean {
    return this.enqueueOrder(VARIANT_TALK_TO_FIRST, agent, target, interaction);
  }

  /**
   * The four order commands share one byte shape: the variant, then
   * `agent`, the thing named (an object or a sim), and `interaction`, each
   * as a varint. `interaction` is last because postcard writes a struct
   * variant's fields in declaration order and it is declared last in every
   * one of `UseObject`, `TalkTo`, `UseObjectFirst` and `TalkToFirst`;
   * emitting it before the named entity would produce bytes that decode
   * without error into a command naming a different entity entirely.
   */
  private enqueueOrder(
    variant: number,
    agent: number,
    named: number,
    interaction: number,
  ): boolean {
    if (!isU32(agent) || !isU32(named) || !isU32(interaction)) return false;
    const bytes = [variant];
    pushVarint(bytes, agent);
    pushVarint(bytes, named);
    pushVarint(bytes, interaction);
    const talk = variant === VARIANT_TALK_TO || variant === VARIANT_TALK_TO_FIRST;
    const participants = talk ? [agent, named] : [agent];
    const command = new Uint8Array(bytes);
    // The label the menu drew for this row: the object's own interaction, or the social vocabulary's.
    const label = this.orderGate === null ? null : (talk ? this.socialLabels() : this.interactionLabels(named))[interaction] ?? null;
    return this.stagePlayerOrder(participants, token => this.handle.enqueue_confirmed_order(command, token), label);
  }

  /**
   * One label per social-vocabulary entry, in the index order `talkTo`'s
   * `interaction` uses - the rows for a flyout over a fellow sim.
   */
  socialLabels(): string[] {
    return this.handle.social_labels();
  }

  /** Clears `agent`'s queued orders, returning it to autonomy. */
  cancelIntents(agent: number): boolean {
    if (!isU32(agent)) return false;
    const bytes = [VARIANT_CANCEL_INTENTS];
    pushVarint(bytes, agent);
    return this.enqueueCommand(new Uint8Array(bytes));
  }

  /**
   * Sets the tick multiplier: 0 pauses, 1 is real time, higher is
   * faster. Never changes `dt` ([D2]) - it changes how many times the
   * driver calls `tick` per frame.
   *
   * It travels as a command even though the simulation applies nothing
   * for it, and that is deliberate: the command log has to record it to
   * replay a session faithfully, and a second channel for "the one
   * player action that is not a command" is exactly the crack [D-2]
   * exists to close.
   *
   * A `u8`, so this is one raw byte rather than a varint.
   */
  setSpeed(ticksPerFrame: number): boolean {
    if (!Number.isInteger(ticksPerFrame)) return false;
    if (ticksPerFrame < 0 || ticksPerFrame > 0xff) return false;
    return this.enqueueCommand(
      new Uint8Array([VARIANT_SET_SPEED, ticksPerFrame]),
    );
  }

  /**
   * The seven need levels of the entity at `entityIndex`, in `NeedId`
   * index order, or an **empty array** when that index names nothing
   * live or names something with no needs - a smart object, or a sim
   * that despawned between the frame and the click.
   *
   * The need-bar panel calls this each frame for whichever sim is
   * selected and holds nothing of its own ([D-5]): the DOM renders
   * simulation state and never owns it, so there is no cached "the
   * selected sim's hunger" here for a replay to disagree with.
   *
   * A **copy**, not a view, unlike the render arrays: seven floats for
   * one entity is not per-frame bulk data, and a view would have to
   * survive every later reallocation of WASM memory for no benefit -
   * the same trade `wallTiles` makes.
   */
  needsOf(entityIndex: number): Float32Array {
    if (!isU32(entityIndex)) return new Float32Array(0);
    return this.handle.needs_of(entityIndex);
  }

  /**
   * The labels of the interactions the object at `entityIndex` offers, in
   * interaction-index order, or an **empty array** when that index names
   * nothing live or names something that is not a smart object - a sim, or
   * an object that despawned between the right click and the handler.
   *
   * The right-click flyout builds one row per entry and holds no list of
   * its own ([D-5]). A table of labels on this side would be a second copy
   * of every object's interaction list, kept in sync by nobody, and it
   * would fail the way a mislabelled need bar fails: every row drawn,
   * every click accepted, and the wording attached to the wrong verb.
   *
   * **The order is the interaction index**, so nothing here may sort or
   * filter it; row `n` is `Intent::interaction` `n`.
   *
   * A **copy**, not a view, like `wallTiles` and `needNames`: it is read on
   * a right click rather than per frame, so [D11] has nothing to say about
   * it.
   */
  interactionLabels(entityIndex: number): string[] {
    if (!isU32(entityIndex)) return [];
    return this.handle.interaction_labels(entityIndex);
  }

  /** The interaction a left click on `entityIndex` starts. */
  defaultInteraction(entityIndex: number): number {
    if (!isU32(entityIndex)) return 0;
    return this.handle.default_interaction(entityIndex);
  }

  /**
   * What to call `entityIndex` in a flyout heading: a sim's display name
   * or an object's authored name, whichever it has.
   *
   * One accessor rather than making the caller choose, because the caller
   * that needs it - `resolveRightClick` - already knows whether it picked
   * an agent and would be writing that branch twice. Both boundary reads
   * return the empty string for the kind they are not about, so "whichever
   * is non-empty" is the whole rule.
   *
   * Empty means nothing worth naming, and the flyout draws no heading.
   */
  entityName(entityIndex: number): string {
    const sim = this.simName(entityIndex);
    return sim === '' ? this.objectName(entityIndex) : sim;
  }

  /** Primary object type or legacy name; empty when the entity is not furniture. */
  objectName(entityIndex: number): string {
    if (!isU32(entityIndex)) return '';
    return this.handle.object_name_of(entityIndex);
  }

  objectDetails(entityIndex: number): import('./ui/object-identity.js').ObjectDetails | undefined {
    if (!isU32(entityIndex)) return undefined;
    const values = this.handle.object_details_of(entityIndex);
    return values.length === 2 ? { modelName: values[0], description: values[1] } : undefined;
  }

  /**
   * The display name of the sim at `entityIndex`, or the **empty string**
   * for anything else - an object, a stale index, or a stress-mode filler
   * agent, none of which have names to show. The needs panel treats empty
   * as "hide the caption" rather than telling the cases apart, because the
   * useful response to all of them is identical.
   *
   * Read on selection change and throttled with the bars, so the string
   * copy across the boundary is off every per-frame path.
   */
  simName(entityIndex: number): string {
    if (!isU32(entityIndex)) return '';
    return this.handle.sim_name(entityIndex);
  }

  /**
   * The sim's stable identity, or `null` for objects, stale indices and
   * bare agents. The boundary carries u32::MAX as the in-band absent
   * value; it is normalised to `null` here so no caller compares
   * against a sentinel.
   */
  simIdOf(entityIndex: number): number | null {
    if (!isU32(entityIndex)) return null;
    const id = this.handle.sim_id_of(entityIndex);
    return id === 0xffff_ffff ? null : id;
  }

  /**
   * The sim's accumulated satisfaction - the M2e second axis - or null
   * for anything without a ledger. The boundary's -1 is in-band the way
   * simIdOf's MAX is, and unreachable by a real ledger (it clamps at
   * zero). Read by both the debug overlay and the normal HUD.
   */
  satisfactionOf(entityIndex: number): number | null {
    if (!isU32(entityIndex)) return null;
    const value = this.handle.satisfaction_of(entityIndex);
    return value < 0 ? null : value;
  }

  /**
   * Fourteen floats, drain then satisfaction, or empty. A copy across
   * the boundary; debug-overlay read, never per-frame.
   */
  personalityOf(entityIndex: number): Float32Array {
    if (!isU32(entityIndex)) return new Float32Array(0);
    return this.handle.personality_of(entityIndex);
  }

  cleanlinessOf(entityIndex: number): number | null {
    return this.handle.cleanliness_of(entityIndex) ?? null;
  }

  simDetailsOf(entityIndex: number): SimDetails | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.sim_details_of(entityIndex);
    if (values.length < 15 || (values.length - 15) % 3 !== 0) return null;
    const labels = this.handle.sim_details_labels_of(entityIndex);
    if (labels.length !== (values.length - 15) / 3 * 2) return null;
    const sleepOffsetTicks = values[0];
    if (!Number.isInteger(sleepOffsetTicks) || sleepOffsetTicks < -2_147_483_648 || sleepOffsetTicks > 2_147_483_647) return null;
    const factors = Array.from(values.slice(1, 15));
    if (factors.some(value => !Number.isFinite(value) || value < 0)) return null;
    const repeated: SimDetails['repeated'][number][] = [];
    for (let offset = 15, row = 0; offset < values.length; offset += 3, row += 1) {
      const [object, activity, repetition] = values.slice(offset, offset + 3);
      if (!isU32(object) || !isU32(activity) || !Number.isFinite(repetition) || repetition < 0 || repetition > 1) return null;
      repeated.push({ key: `${object}:${activity}`, object: labels[row * 2],
        activity: labels[row * 2 + 1], repetition });
    }
    return { sleepOffsetTicks, drain: factors.slice(0, 7), refill: factors.slice(7), repeated };
  }

  bedPlacesOf(entityIndex: number): readonly BedPlaceStatus[] | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.bed_places_of(entityIndex);
    if (values[0] !== 1 || (values.length - 1) % 6 !== 0) return null;
    const places: BedPlaceStatus[] = [];
    const assignees = new Set<number>();
    const occupants = new Set<number>();
    for (let offset = 1; offset < values.length; offset += 6) {
      const [bed, ordinal, x, y, assignee, occupant] = values.slice(offset, offset + 6);
      if (!isU32(bed) || !isU32(ordinal) || ordinal > 255 || !Number.isFinite(x) || !Number.isFinite(y)
        || (assignee !== -1 && !isU32(assignee)) || (occupant !== -1 && !isU32(occupant))) return null;
      const previous = places.at(-1);
      if (previous && (bed < previous.bed || (bed === previous.bed && ordinal <= previous.ordinal))) return null;
      if ((assignee !== -1 && assignees.has(assignee)) || (occupant !== -1 && occupants.has(occupant))) return null;
      if (assignee !== -1) assignees.add(assignee);
      if (occupant !== -1) occupants.add(occupant);
      places.push({ bed, ordinal, label: `Bed at (${x}, ${y}), place ${ordinal + 1}: ${this.objectName(bed)}`,
        assignee: assignee === -1 ? null : assignee, occupant: occupant === -1 ? null : occupant,
        assigneeName: assignee === -1 ? null : this.simName(assignee),
        occupantName: occupant === -1 ? null : this.simName(occupant) });
    }
    return places;
  }

  setBedAssignment(agent: number, place: BedPlace | null): boolean {
    if (!isU32(agent) || (place !== null && (!isU32(place.bed) || !isU32(place.ordinal) || place.ordinal > 255))) return false;
    return this.handle.set_bed_assignment(agent, place?.bed, place?.ordinal ?? 0);
  }

  lastBedAssignmentResult(): BedAssignmentResult | null {
    const sequence = this.handle.bed_assignment_sequence();
    const values = this.handle.last_bed_assignment_result();
    if (typeof sequence !== 'bigint' || sequence <= 0n || values.length !== 5 || Array.from(values).some(value => !isU32(value))) return null;
    const [agent, hasPlace, bed, ordinal, refusal] = values;
    if ((hasPlace !== 0 && hasPlace !== 1) || ordinal > 255 || (hasPlace === 0 && (bed !== 0 || ordinal !== 0))
      || (refusal !== 0 && !Object.hasOwn(BED_ASSIGNMENT_REASONS, refusal))) return null;
    return { sequence, agent, place: hasPlace ? { bed, ordinal } : null, reason: refusal === 0 ? null : BED_ASSIGNMENT_REASONS[refusal] };
  }

  /**
   * Interleaved [simId, feeling, ...] pairs in key order, or empty.
   * Same copy-and-cadence contract as `personalityOf`.
   */
  relationshipsOf(entityIndex: number): Float32Array {
    if (!isU32(entityIndex)) return new Float32Array(0);
    return this.handle.relationships_of(entityIndex);
  }

  shynessOf(entityIndex: number): number | null {
    if (!isU32(entityIndex)) return null;
    const value = this.handle.shyness_of(entityIndex);
    return value === 0 ? null : value;
  }

  honestyOf(entityIndex: number): number | null {
    if (!isU32(entityIndex)) return null;
    const value = this.handle.honesty_of(entityIndex);
    return value === 0 ? null : value;
  }

  startCardGame(
    hostEntity: number,
    tableEntity: number,
    guestEntities: readonly number[],
    durationTicks: number,
  ): boolean {
    if (!isU32(hostEntity) || !isU32(tableEntity) || !isU32(durationTicks) || durationTicks > 0xffff) {
      return false;
    }
    if (guestEntities.length < 1 || guestEntities.length > 3 || !guestEntities.every(isU32)) {
      return false;
    }
    return this.handle.start_card_game(
      hostEntity,
      tableEntity,
      new Uint32Array(guestEntities),
      durationTicks,
    );
  }

  endCardGame(sessionId: bigint): boolean {
    if (sessionId < 0n || sessionId > 0xffff_ffff_ffff_ffffn) return false;
    const lo = Number(sessionId & 0xffff_ffffn);
    const hi = Number((sessionId >> 32n) & 0xffff_ffffn);
    return this.handle.end_card_game(lo, hi);
  }

  cardGameSetup(hostEntity: number, tableEntity: number): CardGameSetupView | null {
    if (!isU32(hostEntity) || !isU32(tableEntity)) return null;
    return decodeCardGameSetup(this.handle.card_game_setup(hostEntity, tableEntity));
  }

  activeCardGames(): CardGameSessionView[] {
    return decodeActiveCardGames(this.handle.active_card_games());
  }

  entityCardGame(entityIndex: number): CardGameSessionView | null {
    if (!isU32(entityIndex)) return null;
    return decodeCardGameSession(this.handle.entity_card_game(entityIndex));
  }

  takeCardGameFeedback(): string | null {
    const message = this.handle.take_card_game_feedback();
    return message === '' ? null : message;
  }

  isVisitor(entityIndex: number): boolean {
    if (!isU32(entityIndex)) return false;
    return this.handle.is_visitor(entityIndex);
  }

  scheduleGathering(
    hostEntity: number,
    startHour: number,
    guestSimIds: readonly number[],
    includePlusOnes: readonly number[] = [],
  ): boolean {
    if (!isU32(hostEntity) || !isU32(startHour) || startHour > 23) return false;
    if (guestSimIds.length === 0 || !guestSimIds.every(isU32) || !includePlusOnes.every(isU32)) {
      return false;
    }
    return this.handle.schedule_gathering(
      hostEntity,
      startHour,
      new Uint32Array(guestSimIds),
      new Uint32Array(includePlusOnes),
    );
  }

  introduceGatheringGuest(actorEntity: number, guestSimId: number, targetSimId: number): boolean {
    if (!isU32(actorEntity) || !isU32(guestSimId) || !isU32(targetSimId)) return false;
    return this.handle.introduce_gathering_guest(actorEntity, guestSimId, targetSimId);
  }

  callGatheringDinner(actorEntity: number): boolean {
    if (!isU32(actorEntity)) return false;
    return this.handle.call_gathering_dinner(actorEntity);
  }

  endGathering(cancel = false): boolean {
    return this.handle.end_gathering(cancel);
  }

  gatheringPlanner(hostEntity: number, startHour: number): GatheringPlannerView | null {
    if (!isU32(hostEntity) || !isU32(startHour) || startHour > 23) return null;
    return decodeGatheringPlanner(this.handle.gathering_planner(hostEntity, startHour));
  }

  activeGathering(): ActiveGatheringView | null {
    return decodeActiveGathering(this.handle.active_gathering());
  }

  neighborhoodOverview(selectedSimId: number | null): NeighborhoodOverview | null {
    const simId = selectedSimId !== null && isU32(selectedSimId) ? selectedSimId : undefined;
    return decodeNeighborhoodOverview(this.handle.neighborhood_overview(simId));
  }

  takeGatheringFeedback(): string | null {
    const message = this.handle.take_gathering_feedback();
    return message === '' ? null : message;
  }

  careerMinigamesEnabled(): boolean {
    return this.handle.career_minigames_enabled();
  }

  setCareerMinigamesEnabled(enabled: boolean): boolean {
    return this.handle.set_career_minigames_enabled(enabled);
  }

  activeCareerMinigameOffer(): ActiveCareerOfferView | null {
    return decodeActiveCareerOffer(this.handle.active_career_minigame_offer());
  }

  careerMinigameSummary(entityIndex: number): CareerMinigameSummaryView | null {
    if (!isU32(entityIndex)) return null;
    return decodeCareerMinigameSummary(this.handle.career_minigame_summary(entityIndex));
  }

  dismissCareerMinigame(offerId: bigint, expired = false): boolean {
    if (offerId < 0n || offerId > 0xffff_ffff_ffff_ffffn) return false;
    const lo = Number(offerId & 0xffff_ffffn);
    const hi = Number((offerId >> 32n) & 0xffff_ffffn);
    return this.handle.dismiss_career_minigame(lo, hi, expired);
  }

  settleCareerMinigame(
    offerId: bigint,
    bonusCents: number,
    score: number,
    maxScore: number,
  ): boolean {
    if (offerId < 0n || offerId > 0xffff_ffff_ffff_ffffn) return false;
    if (!Number.isInteger(bonusCents) || bonusCents < 0 || bonusCents > 1_000_000) return false;
    if (!Number.isInteger(score) || score < 0 || score > 0xffff) return false;
    if (!Number.isInteger(maxScore) || maxScore < 0 || maxScore > 0xffff) return false;
    const lo = Number(offerId & 0xffff_ffffn);
    const hi = Number((offerId >> 32n) & 0xffff_ffffn);
    return this.handle.settle_career_minigame(lo, hi, bonusCents, score, maxScore);
  }

  takeCareerMinigameFeedback(): string | null {
    const message = this.handle.take_career_minigame_feedback();
    return message === '' ? null : message;
  }

  /**
   * Overall mood score followed by each active moodlet's score, or empty.
   * The aligned text half comes from `moodSummaryOf`; both are copies read
   * synchronously by the selected-person panel, with no tick between them.
   */
  moodSnapshotOf(entityIndex: number): Float32Array {
    if (!isU32(entityIndex)) return new Float32Array(0);
    return this.handle.mood_snapshot_of(entityIndex);
  }

  /**
   * Overall mood label followed by each active moodlet's label, or empty.
   * The simulation owns the score bands and wording; the shell validates and
   * renders the projection without recreating either rule.
   */
  moodSummaryOf(entityIndex: number): string[] {
    if (!isU32(entityIndex)) return [];
    return this.handle.mood_summary_of(entityIndex);
  }

  /** One name per pack item kind, in pack order. Read once, like needNames. */
  itemKinds(): string[] {
    return this.handle.item_kinds();
  }

  /**
   * The sim's mid-errand status line, or null when it is not on one -
   * the boundary's empty string is in-band the way simName's is.
   */
  chainStatusOf(entityIndex: number): string | null {
    if (!isU32(entityIndex)) return null;
    const status = this.handle.chain_status_of(entityIndex);
    return status === '' ? null : status;
  }

  /**
   * Why the sim is not acting - blocked, restless or both - or null
   * when nothing holds it back. The boundary's empty string is in-band
   * the way simName's is.
   */
  stallReasonOf(entityIndex: number): string | null {
    if (!isU32(entityIndex)) return null;
    const reason = this.handle.stall_reason_of(entityIndex);
    return reason === '' ? null : reason;
  }

  activityStatusOf(entityIndex: number): ActivityStatus | null {
    if (!isU32(entityIndex)) return null;
    return decodeActivityStatus(this.handle.activity_status_of(entityIndex));
  }

  /** Current action (or an empty first entry), then unserved orders in order. */
  actionQueueOf(entityIndex: number, maxRows?: number): string[] {
    if (!isU32(entityIndex) || (maxRows !== undefined && !isU32(maxRows))) return [];
    return maxRows === undefined ? this.handle.action_queue_of(entityIndex)
      : this.handle.action_queue_window_of(entityIndex, maxRows);
  }

  actionQueueRowsOf(entityIndex: number, maxRows = 0xffffffff): ActionQueueRow[] {
    if (!isU32(entityIndex) || !isU32(maxRows)) return [];
    const words = this.handle.action_queue_rows_of(entityIndex, maxRows);
    if (words.length % 6 !== 0) throw new Error('Malformed player-order queue rows.');
    const rows: ActionQueueRow[] = [];
    for (let at = 0; at < words.length; at += 6) {
      const [id,label,phase,role,counterpart,reason] = words.slice(at, at + 6);
      if (!phase || !['initiator','incoming'].includes(role)) throw new Error('Malformed player-order queue row.');
      rows.push({orderId:id ? wireIdentity(id) : null,label,phase,role,counterpart:counterpart ? wireEntity(counterpart) : null,reason:reason || null});
    }
    return rows;
  }

  orderEventsSince(cursor: string): OrderEventBatch {
    wireIdentity(cursor);
    const words = this.handle.order_events_since(cursor);
    if (words.length < 2 || (words.length - 2) % 9 !== 0 || !['0','1'].includes(words[1])) throw new Error('Malformed player-order events.');
    const batch: OrderEventBatch = {nextCursor:wireIdentity(words[0]),expired:words[1] === '1',events:[]};
    let previous = BigInt(cursor);
    for (let at = 2; at < words.length; at += 9) {
      const [sequence,tick,actor,counterpart,id,action,phase,reason,blocking] = words.slice(at, at + 9);
      wireIdentity(sequence);
      const tickValue = wireIdentity(tick);
      if (BigInt(sequence) <= previous || BigInt(sequence) > BigInt(batch.nextCursor)
        || !action || !phase) throw new Error('Malformed player-order event.');
      previous = BigInt(sequence);
      const event: OrderEvent = {sequence,tick:tickValue,actor:wireEntity(actor),counterpart:counterpart ? wireEntity(counterpart) : null,
        orderId:wireIdentity(id),action,phase,reason:reason || null,blockingState:blocking || null};
      if (phase === 'failed' && this.readOrderFailureCause) {
        const cause = this.readOrderFailureCause(sequence);
        if (typeof cause !== 'string') throw new Error('Malformed player-order failure cause.');
        if (cause) event.failureCause = cause;
      }
      batch.events.push(event);
    }
    return batch;
  }

  workConflictsOf(participants: readonly number[]): WorkConflict {
    if (!participants.every(isU32)) throw new Error('Invalid work conflict participants.');
    const words = this.handle.work_conflicts_of(Uint32Array.from(participants));
    if (words.length < 1 || (words.length - 1) % 5 !== 0) throw new Error('Malformed work conflict.');
    const conflict: WorkConflict = {token:wireIdentity(words[0]),people:[]};
    const phases: Readonly<Record<string,string>> = {'1':'due','2':'outbound','3':'working','4':'returning'};
    for (let at = 1; at < words.length; at += 5) {
      const [entity,name,phase,remaining,total] = words.slice(at, at + 5);
      const remainingMinutes = wireNumber(remaining), totalMinutes = wireNumber(total);
      if (!phases[phase] || remainingMinutes < 0 || totalMinutes < remainingMinutes) throw new Error('Malformed work conflict person.');
      conflict.people.push({entity:wireEntity(entity),name,phase:phases[phase],remainingMinutes,totalMinutes});
    }
    return conflict;
  }

  /** How many player orders the sim still has waiting; 0 for none. */
  queuedOrdersOf(entityIndex: number): number {
    if (!isU32(entityIndex)) return 0;
    return this.handle.queued_orders_of(entityIndex);
  }

  /** The household's money in whole dollars, rounded down - E4. One number for the lot, not per sim. */
  funds(): number {
    return this.handle.funds();
  }

  /** The household's money to the cent (land expansion, issue 254). */
  fundsCents(): number {
    return this.handle.funds_cents();
  }

  /**
   * The household's bills at a glance ([WB-panel] in
   * `docs/specs/2026-10-18-wages-and-bills.md`), or null in a world without
   * a lot, where there are none, and for anything the boundary should not
   * have sent.
   */
  billsOverview(): BillsOverview | null {
    return parseBillsOverview(Array.from(this.handle.bills_overview()));
  }

  /** The next bills in payment order, with what each has come to and is expected to come to. */
  billsNext(): NextBill[] {
    return parseNextBills(Array.from(this.handle.bills_next()));
  }

  /** The lines of next bill `kind`, 0 rent to 3 transportation. */
  billsLines(kind: number): BillLine[] {
    if (!isU32(kind) || kind > 3) return [];
    return parseBillLines(Array.from(this.handle.bills_lines(kind)));
  }

  /** The overdue bills, oldest first. */
  billsOverdue(): IssuedBill[] {
    return parseIssuedBills(Array.from(this.handle.bills_overdue()));
  }

  /** The bills of the last issued month, paid or not. */
  billsLastMonth(): IssuedBill[] {
    return parseIssuedBills(Array.from(this.handle.bills_last_month()));
  }

  /** The usage kinds' labels: the use kinds, then the daily kinds, as bill lines index them. */
  billKindLabels(): BillKindLabels {
    const labels = Array.from(this.handle.bill_kind_labels());
    const uses = this.handle.bill_use_kind_count();
    return uses <= labels.length
      ? { uses: labels.slice(0, uses), daily: labels.slice(uses) }
      : { uses: [], daily: [] };
  }

  /**
   * One shift's pay with the night premium, in cents, while the person holds
   * a night shift; null for anyone else ([WB-panel], the Career tab).
   */
  nightPayCentsOf(entityIndex: number): number | null {
    if (!isU32(entityIndex)) return null;
    const cents = this.handle.night_pay_cents_of(entityIndex);
    return Number.isSafeInteger(cents) && cents >= 0 ? cents : null;
  }

  /** How many percent more a night shift pays ([WB-wages]). */
  nightShiftPremiumPercent(): number {
    return this.handle.night_shift_premium_percent();
  }

  /**
   * Interleaved [pack trait index, live state, ...] pairs, or empty.
   * Same copy-and-cadence contract as `personalityOf`; the indices
   * resolve against `traitLabels`/`traitKinds`.
   */
  traitsOf(entityIndex: number): Float32Array {
    if (!isU32(entityIndex)) return new Float32Array(0);
    return this.handle.traits_of(entityIndex);
  }

  /** One label per pack trait, in pack order. Read once, like needNames. */
  traitLabels(): string[] {
    return this.handle.trait_labels();
  }

  /** "disposition" | "capability" | "condition" per pack trait, aligned with traitLabels. */
  traitKinds(): string[] {
    return this.handle.trait_kinds();
  }

  /** One plain sentence per pack trait, aligned with traitLabels - [TL-panel]. */
  traitDescriptions(): string[] {
    return this.handle.trait_descriptions();
  }

  /**
   * Every content skill for the person at `entityIndex`, in pack order, or
   * null for anything that is not a living person and for a reading that
   * does not line up with `skillLevels` one triple per skill. A copy across
   * the boundary; the Skills view reads it only while it is open.
   */
  skillsOf(entityIndex: number): SkillStanding[] | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.skills_of(entityIndex);
    const levels = this.handle.skill_levels();
    if (values.length === 0 || values.length !== levels.length * 3) return null;
    const skills: SkillStanding[] = [];
    for (let skill = 0; skill < levels.length; skill += 1) {
      const [level, progress, mastery] = values.slice(skill * 3, skill * 3 + 3);
      if (!Number.isInteger(level) || level < 0 || level > levels[skill]
        || !(progress >= 0 && progress < 1) || !(mastery >= 0 && mastery <= 1)) return null;
      skills.push({ level, progress, mastery });
    }
    return skills;
  }

  /** One label per content skill, in pack order. Read once, like traitLabels. */
  skillLabels(): string[] {
    return this.handle.skill_labels();
  }

  /** One plain sentence per content skill, aligned with skillLabels. */
  skillDescriptions(): string[] {
    return this.handle.skill_descriptions();
  }

  /** The top level of each content skill, aligned with skillLabels. */
  skillLevels(): number[] {
    return Array.from(this.handle.skill_levels());
  }

  /**
   * The word for each affinity value of the person at `entityIndex`, in
   * pack order - Loves, Likes, Indifferent, Dislikes or Hates, worded by the
   * simulation from the edges in tuning ([OA-hud]). Null for anything that
   * is not a living person and for a reading holding any other word. A copy
   * across the boundary; the Likes and dislikes view reads it only while it
   * is open.
   */
  affinityWordsOf(entityIndex: number): AffinityWord[] | null {
    if (!isU32(entityIndex)) return null;
    const words = this.handle.affinity_words_of(entityIndex);
    if (words.length === 0 || !words.every(isAffinityWord)) return null;
    return words;
  }

  /** One label per affinity kind, in pack order. Read once, like skillLabels. */
  affinityLabels(): string[] {
    return this.handle.affinity_labels();
  }

  /**
   * The word for each listed subject of the person at `entityIndex`, in
   * content order, worded by the simulation from the same edges as
   * affinityWordsOf. A subject the person cannot offer reads as the empty
   * string. Null for anything that is not a living person and for a reading
   * holding any other word. Read only; subjects are never saved or edited.
   */
  subjectWordsOf(entityIndex: number): SubjectWord[] | null {
    if (!isU32(entityIndex)) return null;
    const words = this.handle.subject_words_of(entityIndex);
    if (words.length === 0 || !words.every(isSubjectWord)) return null;
    return words;
  }

  /** One label per listed subject, in content order. Read once, like affinityLabels. */
  subjectLabels(): string[] {
    return this.handle.subject_labels();
  }

  /** The front door's line as an `[x, y]` pair, or empty ([WB-draw]). */
  frontDoorLines(): Uint32Array {
    return Uint32Array.from(this.handle.front_door_lines());
  }

  /** `[interior shade at noon, exposure lost per tile]` ([OS-daylight]). */
  daylightTuning(): [number, number] {
    const [shade, reach] = this.handle.daylight_tuning();
    return [shade, reach];
  }

  /** Each personality's name, in pack order ([CS-command] in `docs/specs/2026-09-22-create-a-sim.md`). */
  personalityLabels(): string[] {
    return this.handle.personality_labels();
  }

  /** What each personality is like, aligned with `personalityLabels` ([CS-personality]). */
  personalityDescriptions(): string[] {
    return this.handle.personality_descriptions();
  }

  /** `[size, most]`: how many live here and the most that may ([CS-command]). */
  householdSize(): [number, number] {
    const [size, most] = this.handle.household_size();
    return [size, most];
  }

  /** `[nameChars, traits]`: the most characters a newcomer's name may have, and the most traits. */
  housemateLimits(): [number, number] {
    const [nameChars, traits] = this.handle.housemate_limits();
    return [nameChars, traits];
  }

  /** Stages a move-in ([CS-command]); queue acceptance only, read the outcome from `lastHousemateResult`. */
  addHousemate(name: string, personality: number, traits: readonly number[], instinct: number | null = null): boolean {
    if (instinct === null) return this.handle.add_housemate(name, personality, Float64Array.from(traits));
    if (!Number.isInteger(instinct) || instinct < 0 || instinct > 100) return false;
    return this.handle.add_housemate_with_instinct(name, personality, Float64Array.from(traits), instinct);
  }

  selfPreservationOf(entity: number): number | null {
    if (!isU32(entity)) return null;
    const value = this.handle.self_preservation_of(entity);
    return Number.isInteger(value) && value >= 0 && value <= 100 ? value : null;
  }

  /** The drain's answer to the last move-in, or null before the first. */
  lastHousemateResult(): HousemateResult | null {
    const values = this.handle.last_housemate_result();
    return values.length === 0 ? null
      : { reason: housemateReason(values[0]), sim: values[1] === 0xffffffff ? null : values[1],
        handled: values[2] };
  }

  /**
   * Stages an edit of the living person with this SimId ([ES-atomic]): the
   * name, the personality (null keeps the current one), the whole trait
   * list and a relation code to each relative by SimId, `NO_RELATION`
   * clearing one. Queue acceptance only; read the outcome from
   * `lastEditResult`.
   */
  editHousemate(
    sim: number,
    name: string,
    personality: number | null,
    traits: readonly number[],
    ties: readonly (readonly [number, number])[],
  ): boolean {
    const flat = new Float64Array(ties.length * 2);
    ties.forEach(([relative, code], at) => {
      flat[at * 2] = relative;
      flat[at * 2 + 1] = code;
    });
    return this.handle.edit_housemate(
      sim, name, personality === null, personality ?? 0, Float64Array.from(traits), flat,
    );
  }

  /** The drain's answer to the last edit, or null before the first. */
  lastEditResult(): EditResult | null {
    const values = this.handle.last_edit_result();
    return values.length === 0 ? null
      : { reason: editReason(values[0]), sim: values[1] === 0xffffffff ? null : values[1], handled: values[2] };
  }

  /** The archetype an editor may mark as current for this entity, or null for "Keep current personality". */
  personalityIndexOf(entity: number): number | null {
    if (!isU32(entity)) return null;
    const index = this.handle.personality_index_of(entity);
    return index === 0xffffffff ? null : index;
  }

  /**
   * The label of the sim's career, or null for the unemployed and for
   * everything that is not a sim - the boundary's empty string is
   * in-band the way simName's is.
   */
  careerOf(entityIndex: number): string | null {
    if (!isU32(entityIndex)) return null;
    const label = this.handle.career_of(entityIndex);
    return label === '' ? null : label;
  }

  /**
   * The working days and shift hours of the sim's career, or null for the
   * unemployed and for everything that is not a sim. `workingDays` is a
   * mask with bit 0 for Monday through bit 6 for Sunday; the two times are
   * ticks of the day clock.
   */
  careerScheduleOf(
    entityIndex: number,
  ): { workingDays: number; shiftStart: number; shiftTicks: number; kind: number | null; index: number | null } | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.career_schedule_of(entityIndex);
    if (values.length !== 5) return null;
    const [workingDays, shiftStart, shiftTicks, kind, index] = values;
    // A kind past the four named ones keeps the schedule and loses the name
    // (issue 296, [WS-shell] item 6).
    return { workingDays, shiftStart, shiftTicks, kind: isU32(kind) && kind <= 3 ? kind : null,
      index: isU32(index) ? index : null };
  }

  /** The shifts the first level of career path `path` offers; empty for an unknown path. */
  careerPathShifts(path: number): CareerShift[] {
    if (!isU32(path)) return [];
    return careerShifts(this.handle.career_path_shifts(path));
  }

  /** The shifts the person's current level offers; empty without a job. */
  careerShiftsOf(entityIndex: number): CareerShift[] {
    if (!isU32(entityIndex)) return [];
    return careerShifts(this.handle.career_shifts_of(entityIndex));
  }

  /**
   * The selected person's standing in their job, or null for the
   * unemployed and for everything that is not a person. The seventeen
   * numbers are the runtime's `career_report` order.
   */
  careerReport(entityIndex: number): CareerReport | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.career_report(entityIndex);
    if (values.length !== 17 || Array.from(values).some(value => !Number.isFinite(value))) return null;
    const [path, level, levels, pay, payMin, payMax, shifts, mean, last, poor, good, advanceWeeks,
      jobSatisfaction, warned, trend, poorThreshold, goodThreshold] = values;
    if (![path, level, levels, pay, payMin, payMax, shifts, poor, good, advanceWeeks].every(isU32)) return null;
    if (level >= levels || payMin > payMax || pay < payMin || pay > payMax) return null;
    if ((warned !== 0 && warned !== 1) || ![-1, 0, 1].includes(trend)) return null;
    // -1 is the runtime's "none yet"; anything else outside 0 to 100 is not a score.
    const score = (value: number) => value === -1 || (value >= 0 && value <= 100);
    if (!score(mean) || !score(last) || jobSatisfaction < 0 || jobSatisfaction > 100) return null;
    if (poorThreshold < 0 || goodThreshold > 100 || poorThreshold >= goodThreshold) return null;
    return { path, level, levels, pay, payMin, payMax, shifts, mean: mean === -1 ? null : mean,
      last: last === -1 ? null : last, poor, good, advanceWeeks, jobSatisfaction, warned: warned === 1,
      trend: trend as -1 | 0 | 1, poorThreshold, goodThreshold };
  }

  careerAttendanceOf(entityIndex: number): readonly number[] {
    if (!isU32(entityIndex)) return [];
    const values = Array.from(this.handle.career_attendance_of(entityIndex));
    return values.length === 8 && values.every(Number.isFinite) ? values : [];
  }

  /** The reviewed weeks in week order; empty without a job. */
  careerHistory(entityIndex: number): CareerWeek[] {
    if (!isU32(entityIndex)) return [];
    const values = this.handle.career_history(entityIndex);
    if (values.length % 3 !== 0) return [];
    const weeks: CareerWeek[] = [];
    for (let at = 0; at < values.length; at += 3) {
      const [week, performance, event] = [values[at], values[at + 1], values[at + 2]];
      if (!isU32(week) || !Number.isFinite(performance) || performance < 0 || performance > 100) return [];
      if (!isU32(event) || event > 5) return [];
      if (weeks.length > 0 && week <= weeks[weeks.length - 1].week) return [];
      weeks.push({ week, performance, event });
    }
    return weeks;
  }

  /** The factors behind the shift score, or null without a job. */
  careerFactors(entityIndex: number): CareerFactors | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.career_factors(entityIndex);
    if (values.length !== 6 || Array.from(values).some(value => !Number.isFinite(value))) return null;
    const [fit, traitFit, socialCapacity, socialDemand, mastery, mood] = values;
    return { fit, traitFit, socialCapacity, socialDemand, mastery, mood };
  }

  /** Stages sending the person to work now; the drain reports the outcome through `lastCareerResult`. */
  goToWork(entityIndex: number): boolean {
    if (!isU32(entityIndex)) return false;
    return this.handle.go_to_work(entityIndex);
  }

  /** What the Go to work box shows, or null for anything but a living person or an unusable answer. */
  goToWorkStatus(entityIndex: number): GoToWorkStatus | null {
    if (!isU32(entityIndex)) return null;
    const values = Array.from(this.handle.go_to_work_status(entityIndex));
    if (values.length !== 4 || !values.every(isTick)) return null;
    const [code, startTick, endTick, opensTick] = values;
    if (code >= GO_TO_WORK_STATES.length) return null;
    const state = GO_TO_WORK_STATES[code];
    const nothing = { state, startTick: null, endTick: null, opensTick: null };
    const unnamed = startTick === 0 && endTick === 0 && opensTick === 0;
    if (state === 'none' || state === 'outbound' || state === 'inbound') return unnamed ? nothing : null;
    if (state === 'atWork') {
      return startTick === 0 && opensTick === 0 && endTick > 0 ? { ...nothing, endTick } : null;
    }
    if (state === 'early' && unnamed) return nothing;
    return endTick > startTick && opensTick <= startTick ? { state, startTick, endTick, opensTick } : null;
  }

  /** The reviewed weeks' score inputs, oldest week first; empty when none or when any row is unusable. */
  careerInputHistory(entityIndex: number): CareerInputWeek[] {
    if (!isU32(entityIndex)) return [];
    const values = this.handle.career_input_history(entityIndex);
    if (values.length % 14 !== 0) return [];
    const weeks: CareerInputWeek[] = [];
    for (let at = 0; at < values.length; at += 14) {
      const [week, career, path, level, shifts, attended, fit, traitFit, socialCapacity, socialDemand, mastery, mood,
        missedMinutes, pay] = Array.from(values).slice(at, at + 14);
      if (![week, career, path, level, shifts, attended, pay].every(isU32) || shifts < 1 || shifts > 14 || attended > shifts) return [];
      if (![fit, traitFit, socialCapacity, socialDemand, mastery, mood, missedMinutes].every(Number.isFinite)) return [];
      if (fit < -1 || fit > 1 || mood < -1 || mood > 1 || missedMinutes < 0) return [];
      if ([socialCapacity, socialDemand, mastery].some(value => value < 0 || value > 1)) return [];
      if (weeks.length > 0 && week <= weeks[weeks.length - 1].week) return [];
      weeks.push({ week, career, path, level, shifts, attended, fit, traitFit, socialCapacity, socialDemand, mastery,
        mood, missedMinutes, pay });
    }
    const sources = this.handle.career_input_sources(entityIndex);
    if (sources.length % 4 !== 0) return [];
    const grouped = new Map<number, CareerShiftSource[]>();
    let previous = -1;
    for (let at = 0; at < sources.length; at += 4) {
      const [week, path, level, basePay] = Array.from(sources.slice(at, at + 4));
      if (![week, path, level].every(isU32) || !(basePay === -1 || isU32(basePay)) || week < previous) return [];
      const row = weeks.find(candidate => candidate.week === week);
      if (row === undefined) return [];
      const group = grouped.get(week) ?? [];
      group.push(Object.freeze({ path, level, basePay: basePay === -1 ? null : basePay }));
      if (group.length > row.shifts) return [];
      grouped.set(week, group);
      previous = week;
    }
    for (const [week, group] of grouped) {
      const index = weeks.findIndex(row => row.week === week);
      if (group.length !== weeks[index].shifts) return [];
      weeks[index] = { ...weeks[index], sources: Object.freeze(group) };
    }
    return weeks;
  }

  /** The inputs of the last scored shift, or null before one. */
  careerLastShift(entityIndex: number): CareerShiftInputs | null {
    if (!isU32(entityIndex)) return null;
    const values = Array.from(this.handle.career_last_shift(entityIndex));
    if (values.length !== 7 || !values.every(Number.isFinite)) return null;
    const [fit, traitFit, socialCapacity, mastery, mood, missedMinutes, attended] = values;
    if (fit < -1 || fit > 1 || mood < -1 || mood > 1 || missedMinutes < 0) return null;
    if (socialCapacity < 0 || socialCapacity > 1 || mastery < 0 || mastery > 1) return null;
    if (attended !== 0 && attended !== 1) return null;
    return { fit, traitFit, socialCapacity, mastery, mood, missedMinutes, attended: attended === 1 };
  }

  /** The titles of career path `path`'s levels, in level order; empty for an unknown path. */
  careerLevelTitles(path: number): string[] {
    if (!isU32(path)) return [];
    return Array.from(this.handle.career_level_titles(path));
  }

  /** The labels of the career paths, in path order. */
  careerPathLabels(): string[] {
    return Array.from(this.handle.career_path_labels());
  }

  assignCareer(entityIndex: number, path: number): boolean {
    if (!isU32(entityIndex) || !isU32(path)) return false;
    return this.handle.assign_career(entityIndex, path);
  }

  quitCareer(entityIndex: number): boolean {
    if (!isU32(entityIndex)) return false;
    return this.handle.quit_career(entityIndex);
  }

  /** Stages an assignment holding shift index `shift` of the path's first level. */
  assignCareerShift(entityIndex: number, path: number, shift: number): boolean {
    if (!isU32(entityIndex) || !isU32(path) || !isU32(shift)) return false;
    return this.handle.assign_career_shift(entityIndex, path, shift);
  }

  /** Stages a move to shift index `shift` of the person's current level. */
  changeShift(entityIndex: number, shift: number): boolean {
    if (!isU32(entityIndex) || !isU32(shift)) return false;
    return this.handle.change_shift(entityIndex, shift);
  }

  /** What the drain did with the last career command, or null before any. */
  lastCareerResult(): CareerResult | null {
    const sequence = this.handle.career_result_sequence();
    const values = this.handle.last_career_result();
    if (typeof sequence !== 'bigint' || sequence <= 0n || values.length !== 2) return null;
    const [agent, refusal] = values;
    if (!isU32(agent) || !isU32(refusal)) return null;
    if (refusal === 0) return { sequence, agent, reason: null };
    if (refusal === NOT_DUE_REFUSAL) {
      const words = windowWords(this.handle.go_to_work_window_ticks());
      return words === null ? null : { sequence, agent, reason: `Their next shift is more than ${words} away.` };
    }
    if (!Object.hasOwn(CAREER_REASONS, refusal)) return null;
    return { sequence, agent, reason: CAREER_REASONS[refusal] };
  }

  /** Whether people change path on their own: one household setting. */
  careerChangeAutonomy(): boolean | null {
    const change: unknown = this.handle.career_change_autonomy();
    return typeof change === 'boolean' ? change : null;
  }

  setCareerChangeAutonomy(change: boolean): boolean {
    return this.handle.set_career_change_autonomy(change);
  }

  /**
   * Whether the person looks for work on their own while unemployed, or
   * null for anything but a living person.
   */
  jobSearchOf(entityIndex: number): boolean | null {
    if (!isU32(entityIndex)) return null;
    const values = this.handle.job_search_of(entityIndex);
    if (values.length !== 1 || (values[0] !== 0 && values[0] !== 1)) return null;
    return values[0] === 1;
  }

  /** Stages one person's job search setting; the drain applies it. */
  setJobSearch(entityIndex: number, search: boolean): boolean {
    if (!isU32(entityIndex)) return false;
    return this.handle.set_job_search(entityIndex, search);
  }

  /**
   * The raw index of the selected sim, or `null` when nothing is
   * selected.
   *
   * Read from the simulation rather than remembered here, which is the
   * whole of [D-5]: selection is state a replay has to reproduce, so a
   * copy in the shell would be a second source of truth the simulation
   * could not see.
   *
   * `undefined` is normalised to `null` because that is what wasm-bindgen
   * produces for an absent `Option`, and a shell that tested `=== null`
   * against `undefined` would read "nothing selected" as "something
   * selected" - a `!= null` check is the only one that survives both,
   * and relying on every caller to remember that is the bug.
   */
  selectedIndex(): number | null {
    const index = this.handle.selected_index();
    return index === undefined ? null : index;
  }

  /**
   * The seven need names in `NeedId` index order, which is the order
   * `needsOf` returns levels in.
   *
   * The need bars label themselves from this rather than from a list in
   * TypeScript. Seven strings on this side would be a second copy of the
   * need list kept in sync by nobody, and it would fail in the worst
   * available way: every bar drawn, every number right, and the labels
   * shifted against them. See `SimHandle::need_names`.
   *
   * Called at load and on each roster refresh, so the seven strings it
   * allocates each time are not on any per-frame path.
   */
  needNames(): string[] {
    return this.handle.need_names();
  }

  /**
   * The level a fully satisfied need sits at - the denominator every need
   * bar is drawn against.
   *
   * Across the boundary rather than a `100` in the panel, for the same
   * reason the labels are: a ceiling written here is the shell owning a
   * piece of the need model, and if it ever drifted every bar would be
   * drawn at the wrong scale with every number behind it still correct.
   */
  needMax(): number {
    return this.handle.need_max();
  }

  /**
   * How often the shell should re-read a selected sim's needs, in real
   * milliseconds. `need_bar_refresh_ms` in `content/tuning.toml`.
   *
   * A display rate, not a simulation one: it cannot change what the
   * simulation does, only how often the panel asks what it did. It comes
   * from the tuning file rather than a `const` here because that is where
   * a knob somebody tuning the game will look, and that rule has no
   * exception for the shell.
   */
  needBarRefreshMs(): number {
    return this.handle.need_bar_refresh_ms();
  }

  /**
   * The u64 world digest. Stays a bigint on purpose: coercing it through
   * `Number()` silently drops the low bits, which is exactly the part a
   * digest comparison depends on.
   */
  worldHash(): bigint {
    return this.handle.world_hash();
  }
}
