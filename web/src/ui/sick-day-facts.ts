import type { CareerFactors, CareerReport, SickDayStatus } from '../bridge.js';
import { formatTimeOfDay } from './game-hud.js';
import { illnessNoun } from './household-words.js';
import { goEstimate, shiftScoreNow, type GoEstimate } from './sick-day-estimates.js';
import type { SickDayCause } from './sick-day-words.js';

// The reads behind a sick day's lines, shared by the Career tab's Go to work
// box and the work-conflict dialog so both give the same figures for the same
// moment (illness slice 2).

/** The reads behind the sick-day lines. */
export interface SickDayFacts {
  readonly name: string;
  /** The kind label of the illness the person has now, such as "Flu", or '' once it has ended. */
  readonly illness: string;
  /** The shift score read now, or null when the factors cannot be read. */
  readonly score: number | null;
  /** The tuning's share of a full score a sick day counts, or null when it cannot be read. */
  readonly share: number | null;
  /** The open shift's pay in cents. */
  readonly payCents: number;
  /** Whole minutes of walking to the street from where the person is, or null when the simulation cannot say. */
  readonly travelMinutes: number | null;
  /** The open shift a sick day marks, with its start and end ticks. */
  readonly shift: { readonly startTick: number; readonly endTick: number } | null;
}

/** The bridge reads a sick day's facts come from. `SimBridge` satisfies it. */
export interface SickDayReadSource {
  careerFactors(entity: number): CareerFactors | null;
  nightPayCentsOf?(entity: number): number | null;
  sickDayScoreShare?(): number;
  illnessLabelOf?(entity: number): string;
  simName?(entity: number): string;
}

/**
 * Gathers the facts for `entity`, whose sick day is `sickDay` (null when the
 * Go to work status alone says so). `travelMinutes` is the walk read, which
 * the caller caches. The open shift's pay is the career's pay per shift, or
 * the night shift's pay with its premium.
 */
export function sickDayFacts(
  source: SickDayReadSource, entity: number, report: CareerReport, sickDay: SickDayStatus | null, travelMinutes: number | null,
): SickDayFacts {
  const factors = source.careerFactors(entity);
  const share = source.sickDayScoreShare?.();
  return {
    name: source.simName?.(entity) ?? '',
    illness: source.illnessLabelOf?.(entity) ?? '',
    score: factors === null ? null : shiftScoreNow(factors),
    share: share !== undefined && Number.isFinite(share) ? share : null,
    payCents: source.nightPayCentsOf?.(entity) ?? Math.round(report.pay * 100),
    travelMinutes: travelMinutes !== null && Number.isFinite(travelMinutes) && travelMinutes >= 0 ? travelMinutes : null,
    shift: sickDay?.state === 'home' ? { startTick: sickDay.startTick, endTick: sickDay.endTick } : null,
  };
}

/**
 * The cause a line names: the illness while the person has it; once it has
 * ended, the kind is not read, so the clause naming it is left out.
 */
export function sickDayCause(facts: SickDayFacts): SickDayCause {
  return facts.illness === ''
    ? { name: facts.name, recovered: true, illness: null }
    : { name: facts.name, recovered: false, illness: illnessNoun(facts.illness) };
}

/** What sending the person now would do, and the time of day they would arrive. */
export interface SickDayGo {
  readonly go: GoEstimate;
  readonly arrival: string;
}

/**
 * The Go to work estimate at tick `now` for a shift from `startTick` to
 * `endTick`, or null when the walk or the score cannot be read. A tick is a
 * minute at the shipped day length; `dayTicks` scales it to the clock.
 */
export function sickDayGo(
  facts: SickDayFacts, shift: { readonly startTick: number; readonly endTick: number }, now: number, dayTicks: number,
): SickDayGo | null {
  if (facts.score === null || facts.travelMinutes === null) return null;
  const minutes = (ticks: number) => (ticks * 1440) / dayTicks;
  const go = goEstimate({
    elapsed: minutes(now - shift.startTick), travelMinutes: facts.travelMinutes,
    scheduled: minutes(shift.endTick - shift.startTick), worked: 0, payCents: facts.payCents, score: facts.score,
  });
  const arrivalTick = shift.startTick + (go.arrivalMinutes * dayTicks) / 1440;
  return { go, arrival: formatTimeOfDay(arrivalTick % dayTicks, dayTicks) };
}
