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
  /** The label of the illness kind with this code, or '' while the shell has not seen it named. */
  illnessKindLabelOf?(entity: number, kind: number): string;
}

/** The reads behind one sick day's lines. */
export interface SickDayFacts {
  readonly name: string;
  /** True once the person is well again, with the shift still a sick day. */
  readonly recovered: boolean;
  /** The label of the illness that kept the person home, such as "Flu", or '' when it cannot be named. */
  readonly illness: string;
  /** What sending the person now would come to, or null when the simulation gives none. */
  readonly estimate: GoToWorkEstimate | null;
  /** The open shift a sick day marks, with its start and end ticks. */
  readonly shift: { readonly startTick: number; readonly endTick: number } | null;
}

/** The label of the kind that kept the person home, falling back to the illness they have now. */
export function sickDayIllnessLabel(source: SickDayReadSource, entity: number, kind: number): string {
  return source.illnessKindLabelOf?.(entity, kind) || source.illnessLabelOf?.(entity) || '';
}

/** Gathers the facts for `entity`, whose sick day is `sickDay`, with the simulation's estimate for it. */
export function sickDayFacts(
  source: SickDayReadSource, entity: number, sickDay: SickDayStatus | null, estimate: GoToWorkEstimate | null,
): SickDayFacts {
  const current = source.illnessLabelOf?.(entity) ?? '';
  return {
    name: source.simName?.(entity) ?? '',
    recovered: current === '',
    illness: sickDay === null ? current : sickDayIllnessLabel(source, entity, sickDay.kind),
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
