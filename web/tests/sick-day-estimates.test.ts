import { describe, expect, it } from 'vitest';
import type { GoToWorkEstimate } from '../src/bridge.js';
import { sickDayGo } from '../src/ui/sick-day-estimates.js';

// The simulation works every sick-day figure out (`goToWorkEstimateOf`); the
// shell only puts them into the form the lines take. The shift is 06:00 to
// 14:00 of day 39, at $180 (the approved mockups' story).

const DAY = 1440;
const at = (day: number, hh: number, mm: number) => (day - 1) * DAY + hh * 60 + mm;
const END = at(39, 14, 0);
const estimate = (arrivalTick: number, payCents: number, latePoints: number, stayHomePoints: number): GoToWorkEstimate =>
  ({ arrivalTick, payCents, latePoints, stayHomePoints });

describe('sickDayGo', () => {
  it('page 06: arriving 11:24 gives $59 and 34 off, with 31 off for staying home', () => {
    expect(sickDayGo(estimate(at(39, 11, 24), 5925, 34, 31), END, DAY)).toEqual({
      go: { arrivesInTime: true, points: 34, dollars: 59 }, arrival: '11:24', stayPoints: 31,
    });
  });

  it('shows the arrival as a time of the day, and the pay to the nearest dollar', () => {
    expect(sickDayGo(estimate(at(39, 9, 38), 9825, 16, 32), END, DAY).go.dollars).toBe(98);
    expect(sickDayGo(estimate(at(39, 9, 38), 9850, 16, 32), END, DAY).go.dollars).toBe(99);
    expect(sickDayGo(estimate(at(41, 6, 40), 16500, 0, 32), END, DAY).arrival).toBe('06:40');
  });

  it('page 16: an arrival at or after the shift end does not arrive in time', () => {
    expect(sickDayGo(estimate(at(39, 14, 24), 0, 31, 31), END, DAY).go).toEqual({ arrivesInTime: false, points: 31, dollars: 0 });
    expect(sickDayGo(estimate(END, 0, 31, 31), END, DAY).go.arrivesInTime).toBe(false);
    expect(sickDayGo(estimate(END - 1, 40, 31, 31), END, DAY).go.arrivesInTime).toBe(true);
  });
});
