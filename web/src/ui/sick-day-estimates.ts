import type { CareerFactors } from '../bridge.js';

// The figures behind the sick-day wording (illness slice 2). Each mirrors
// code the simulation already has; the shell adds no rule of its own. The
// mockup notes in `.local-build/mockups/illness-slice-2/index.md` ("How the
// estimates are worked out") name the game code for every step.

/** Minutes of a shift that may be missed before any points come off: `attendance::settlement`. */
const FREE_MISSED_MINUTES = 120;
/** Points lost for each further hour missed: `attendance::settlement`. */
const POINTS_PER_MISSED_HOUR = 10;

/** `careers::shift_score`: what a shift scores from fit, mastery and the mood term, 0 to 100. */
export function shiftScoreNow(factors: CareerFactors): number {
  const score = 50 + 20 * factors.fit + 20 * (factors.mastery - 0.5) + 10 * factors.mood;
  return Math.min(100, Math.max(0, score));
}

/**
 * The points a sick day takes off the shift's score: the part of the full
 * shift's score the weekly review does not count, `score * (1 - share)`,
 * rounded to whole points.
 */
export function stayHomePoints(score: number, share: number): number {
  return Math.round(score * (1 - share));
}

/** What sending a worker to work now would do, from `attendance::settlement`'s rules. */
export interface GoEstimate {
  /** Minutes after the shift's start when the worker would clock in. */
  readonly arrivalMinutes: number;
  /** False when the worker would arrive when the shift is over, so no minute would be worked. */
  readonly arrivesInTime: boolean;
  /** Whole points off the shift's score for the time missed, never more than the score itself. */
  readonly points: number;
  /** Pay for the minutes left after the arrival, to the nearest dollar. */
  readonly dollars: number;
}

export interface GoInputs {
  /** Minutes since the shift began. */
  readonly elapsed: number;
  /** Whole minutes of walking to the street from where the worker is now (`critical_choices::travel_ticks`). */
  readonly travelMinutes: number;
  /** The shift's length in minutes. */
  readonly scheduled: number;
  /** Minutes already worked; 0 on a sick day. */
  readonly worked: number;
  /** The open shift's pay in cents. */
  readonly payCents: number;
  /** The shift score read now, which caps the points off. */
  readonly score: number;
}

export function goEstimate(inputs: GoInputs): GoEstimate {
  const { elapsed, travelMinutes, scheduled, worked, payCents, score } = inputs;
  const arrivalMinutes = elapsed + travelMinutes;
  const workedAtEnd = worked + Math.max(0, scheduled - arrivalMinutes);
  const missed = scheduled - workedAtEnd;
  const deduction = Math.max(0, missed - FREE_MISSED_MINUTES) / 60 * POINTS_PER_MISSED_HOUR;
  return {
    arrivalMinutes,
    arrivesInTime: arrivalMinutes < scheduled,
    points: Math.round(Math.min(deduction, score)),
    // `settlement` truncates the pay to cents; the line shows the nearest dollar.
    dollars: Math.round(Math.trunc(payCents * workedAtEnd / Math.max(1, scheduled)) / 100),
  };
}
