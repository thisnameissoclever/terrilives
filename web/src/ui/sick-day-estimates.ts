import type { GoToWorkEstimate } from '../bridge.js';
import { formatTimeOfDay } from './game-hud.js';

// The Go to work figures of a sick day (illness slice 2). The simulation works
// every one out (`SimBridge.goToWorkEstimateOf`); this only puts them into the
// form the wording takes: whole dollars, whether the walk ends before the
// shift does, and the clock time of the arrival.

/** What sending a worker to work now would do, as the lines show it. */
export interface GoEstimate {
  /** False when the worker would arrive when the shift is over, so no minute would be worked. */
  readonly arrivesInTime: boolean;
  /** Whole points off the shift's score for arriving then. */
  readonly points: number;
  /** Pay for the minutes left after the arrival, to the nearest dollar. */
  readonly dollars: number;
}

/** The estimate with its arrival clock and the stay-home cost. */
export interface SickDayGo {
  readonly go: GoEstimate;
  /** The time of day of the arrival, such as "11:24". */
  readonly arrival: string;
  /** Whole points off the shift's score for staying home. */
  readonly stayPoints: number;
}

/** Puts the simulation's estimate for a shift ending at `shiftEndTick` into its display form. */
export function sickDayGo(estimate: GoToWorkEstimate, shiftEndTick: number, dayTicks: number): SickDayGo {
  return {
    go: {
      arrivesInTime: estimate.arrivalTick < shiftEndTick,
      points: estimate.latePoints,
      dollars: Math.round(estimate.payCents / 100),
    },
    arrival: formatTimeOfDay(estimate.arrivalTick % dayTicks, dayTicks),
    stayPoints: estimate.stayHomePoints,
  };
}
