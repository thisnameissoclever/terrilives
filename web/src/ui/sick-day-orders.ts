import type { GoToWorkEstimate, SickDayStatus } from '../bridge.js';
import { sickDayCause, sickDayFacts, type SickDayReadSource } from './sick-day-facts.js';
import { sickDayGo } from './sick-day-estimates.js';
import { sickDayOrderLines, type SickDayOrderLines } from './sick-day-words.js';

/** The bridge reads the work-conflict dialog's sick-day lines come from. `SimBridge` satisfies it. */
export interface SickDayOrderSource extends SickDayReadSource {
  sickDayOf(entity: number): SickDayStatus | null;
  goToWorkEstimateOf?(entity: number): GoToWorkEstimate | null;
  dayTicks(): number;
}

/**
 * The Cancel and Proceed lines for `entity` in the work-conflict dialog, or
 * null when they are not on a sick day or the simulation gives no estimate,
 * which leaves the shipped sentences. Cancel keeps the walk going and Proceed
 * gives the order while the shift stays a sick day, at the stay-home figure the
 * Career tab shows; both come from the one estimate.
 */
export function sickDayLinesFor(
  source: SickDayOrderSource, entity: number, label: string | null,
): SickDayOrderLines | null {
  const sickDay = source.sickDayOf(entity);
  const estimate = source.goToWorkEstimateOf?.(entity) ?? null;
  if (sickDay?.state !== 'home' || estimate === null) return null;
  const facts = sickDayFacts(source, entity, sickDay, estimate);
  const go = sickDayGo(estimate, sickDay.endTick, source.dayTicks());
  return sickDayOrderLines(sickDayCause(facts), { go: go.go, arrival: go.arrival }, label, go.stayPoints);
}
