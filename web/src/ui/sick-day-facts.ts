import type { GoToWorkEstimate, SickDayStatus } from '../bridge.js';
import { illnessNoun } from './household-words.js';
import type { SickDayCause } from './sick-day-words.js';

// The reads behind a sick day's lines, shared by the Career tab's Go to work
// box and the work-conflict dialog so both give the same figures for the same
// moment (illness slice 2).

/** The reads behind the sick-day lines. `SimBridge` satisfies it. */
export interface SickDayReadSource {
  simName?(entity: number): string;
  /** The kind label of the person's illness now, such as "Flu", or '' when they are well. */
  illnessLabelOf?(entity: number): string;
  /** The person's illness now, or null when they are well. Its kind says whether it is the one that kept them home. */
  illnessOf?(entity: number): { readonly kind: number } | null;
  /** The label of the illness kind with this code, such as "Flu", or null for a code no kind has. */
  illnessKindLabel?(kind: number): string | null;
}

/** The reads behind one sick day's lines. */
export interface SickDayFacts {
  readonly name: string;
  /** True once the illness that kept the person home is over, whether they are well or have a different one now. */
  readonly recovered: boolean;
  /** The label of the illness that kept the person home, such as "Flu", or '' when it cannot be named. */
  readonly illness: string;
  /** What sending the person now would come to, or null when the simulation gives none. */
  readonly estimate: GoToWorkEstimate | null;
  /** The open shift a sick day marks, with its start and end ticks. */
  readonly shift: { readonly startTick: number; readonly endTick: number } | null;
}

/** The label of the kind that kept the person home, or '' when the simulation names no such kind. */
export function sickDayIllnessLabel(source: SickDayReadSource, kind: number): string {
  return source.illnessKindLabel?.(kind) ?? '';
}

/** Gathers the facts for `entity`, whose sick day is `sickDay`, with the simulation's estimate for it. */
export function sickDayFacts(
  source: SickDayReadSource, entity: number, sickDay: SickDayStatus | null, estimate: GoToWorkEstimate | null,
): SickDayFacts {
  const current = source.illnessLabelOf?.(entity) ?? '';
  const now = source.illnessOf?.(entity) ?? null;
  // The shift is a sick day for the kind that kept the person home. A different illness now, or none, is not it.
  const stillIll = sickDay === null || source.illnessOf === undefined
    ? current !== '' : now !== null && now.kind === sickDay.kind;
  return {
    name: source.simName?.(entity) ?? '',
    recovered: !stillIll,
    illness: (sickDay === null ? '' : sickDayIllnessLabel(source, sickDay.kind)) || (stillIll ? current : ''),
    estimate,
    shift: sickDay?.state === 'home' ? { startTick: sickDay.startTick, endTick: sickDay.endTick } : null,
  };
}

/**
 * The cause a line names: the illness while the person has it; once it has
 * ended, the clause naming it stays only when the kind can be named.
 */
export function sickDayCause(facts: SickDayFacts): SickDayCause {
  if (facts.recovered) {
    return { name: facts.name, recovered: true, illness: facts.illness === '' ? null : illnessNoun(facts.illness) };
  }
  return { name: facts.name, recovered: false, illness: illnessNoun(facts.illness) };
}
