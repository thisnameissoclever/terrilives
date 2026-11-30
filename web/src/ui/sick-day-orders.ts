import type { SickDayStatus } from '../bridge.js';
import { stayHomePoints } from './sick-day-estimates.js';
import { sickDayCause, sickDayFacts, sickDayGo, type SickDayReadSource } from './sick-day-facts.js';
import { sickDayOrderLines, type SickDayOrderLines } from './sick-day-words.js';
import type { CareerReport } from '../bridge.js';

/** The bridge reads the work-conflict dialog's sick-day lines come from. `SimBridge` satisfies it. */
export interface SickDayOrderSource extends SickDayReadSource {
  sickDayOf(entity: number): SickDayStatus | null;
  careerReport(entity: number): CareerReport | null;
  goToWorkWalkMinutesOf?(entity: number): number | null;
  clockTick(): number;
  dayTicks(): number;
}

/**
 * The Cancel and Proceed lines for `entity` in the work-conflict dialog, or
 * null when they are not on a sick day or the figures cannot be read, which
 * leaves the shipped sentences. Cancel keeps the walk going (it needs the walk
 * read, so it is left out while that is unavailable); Proceed gives the order
 * and the shift stays a sick day, at the stay-home figure the Career tab shows.
 */
export function sickDayLinesFor(
  source: SickDayOrderSource, entity: number, label: string | null,
): SickDayOrderLines | null {
  const sickDay = source.sickDayOf(entity);
  const report = source.careerReport(entity);
  if (sickDay?.state !== 'home' || report === null) return null;
  const travel = source.goToWorkWalkMinutesOf?.(entity) ?? null;
  const facts = sickDayFacts(source, entity, report, sickDay, travel);
  if (facts.score === null || facts.share === null || facts.shift === null) return null;
  const estimate = sickDayGo(facts, facts.shift, source.clockTick(), source.dayTicks());
  return sickDayOrderLines(sickDayCause(facts), estimate, label, stayHomePoints(facts.score, facts.share));
}
