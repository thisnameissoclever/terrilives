import { describe, expect, it } from 'vitest';
import type { CareerFactors } from '../src/bridge.js';
import { goEstimate, shiftScoreNow, stayHomePoints } from '../src/ui/sick-day-estimates.js';

// The figures behind the sick-day wording, checked against the story table of
// the approved mockups (`.local-build/mockups/illness-slice-2/index.md`, "Story
// figures"): the same elapsed minutes, walk, pay and score must give the same
// arrival, pay and points. The shift is 480 minutes at $180.

const SHIFT = { scheduled: 480, worked: 0, payCents: 18000 };
const factors = (mood: number): CareerFactors =>
  ({ fit: 0.5, traitFit: 0.32, socialCapacity: 0.8, socialDemand: 0.3, mastery: 0.6, mood });

describe('shiftScoreNow', () => {
  it('reads the story: 62 plus ten times the mood term, and the best and worst a person can have', () => {
    expect(shiftScoreNow(factors(0.14))).toBeCloseTo(63.4, 5);
    expect(shiftScoreNow(factors(0.352))).toBeCloseTo(65.52, 5);
    expect(shiftScoreNow(factors(-1))).toBeCloseTo(52, 5);
    expect(shiftScoreNow({ ...factors(1), fit: 1, mastery: 1 })).toBe(90);
    expect(shiftScoreNow({ ...factors(-1), fit: -1, mastery: 0 })).toBe(10);
  });
});

describe('stayHomePoints', () => {
  it('is the part of the score the review does not count, rounded', () => {
    expect(stayHomePoints(63.4, 0.5)).toBe(32);
    expect(stayHomePoints(65.5, 0.5)).toBe(33);
    expect(stayHomePoints(61.8, 0.5)).toBe(31);
    expect(stayHomePoints(63.4, 0.4)).toBe(38);
  });
});

describe('goEstimate', () => {
  it('page 01: lying on the long sofa, 78 minutes at the flu pace, at 08:20', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 140, travelMinutes: 78, score: 63.4 });
    expect(go).toEqual({ arrivalMinutes: 218, arrivesInTime: true, points: 16, dollars: 98 });
  });

  it('page 03: well again and reading, 40 minutes at 09:30', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 210, travelMinutes: 40, score: 65.5 });
    expect(go).toEqual({ arrivalMinutes: 250, arrivesInTime: true, points: 22, dollars: 86 });
  });

  it('page 06: 134 minutes of walking left at 09:10 on the way from the bed', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 190, travelMinutes: 134, score: 61.8 });
    expect(go).toEqual({ arrivalMinutes: 324, arrivesInTime: true, points: 34, dollars: 59 });
  });

  it('page 07: the same walk five minutes earlier gives the same arrival', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 185, travelMinutes: 139, score: 61.8 });
    expect(go.arrivalMinutes).toBe(324);
    expect([go.points, go.dollars]).toEqual([34, 59]);
  });

  it('page 17: seven and a half tiles left at the well pace at 09:40', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 220, travelMinutes: 30, score: 65.5 });
    expect(go).toEqual({ arrivalMinutes: 250, arrivesInTime: true, points: 22, dollars: 86 });
  });

  it('page 16: a walk that ends after the shift earns nothing and does not arrive in time', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 360, travelMinutes: 144, score: 61.9 });
    expect(go.arrivalMinutes).toBe(504);
    expect(go.arrivesInTime).toBe(false);
    expect(go.dollars).toBe(0);
  });

  it('takes nothing off when the walk ends within the first two missed hours', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 10, travelMinutes: 30, score: 63 });
    expect(go).toEqual({ arrivalMinutes: 40, arrivesInTime: true, points: 0, dollars: 165 });
  });

  it('never takes off more than the score the shift has', () => {
    const go = goEstimate({ ...SHIFT, elapsed: 400, travelMinutes: 79, score: 12 });
    expect(go.points).toBe(12);
  });

  it('truncates pay to cents before rounding to the dollar, as settlement does', () => {
    // 18001 * 262 / 480 = 9825.5... cents truncates to 9825, so $98.25 shown as $98.
    const go = goEstimate({ ...SHIFT, payCents: 18001, elapsed: 140, travelMinutes: 78, score: 63.4 });
    expect(go.dollars).toBe(98);
  });
});
