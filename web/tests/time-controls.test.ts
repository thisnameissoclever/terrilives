import { describe, it, expect } from 'vitest';
import { SPEED_OPTIONS } from '../src/ui/time-controls.js';
import { FixedStepDriver } from '../src/frame.js';

describe('SPEED_OPTIONS', () => {
  it('offers Pause, 1x, 2x, and 6x', () => {
    expect(SPEED_OPTIONS.map((option) => option.ticksPerFrame)).toEqual([
      0, 1, 2, 6,
    ]);
    // Distinct labels, because two buttons reading the same thing is a
    // control the player cannot use even when it works.
    const labels = SPEED_OPTIONS.map((option) => option.label);
    expect(new Set(labels).size).toBe(labels.length);
  });

  it('offers only speeds the driver accepts, and each runs its own multiple', () => {
    const ELAPSED_MS = 1000;
    const counts = SPEED_OPTIONS.map((option) => {
      const driver = new FixedStepDriver(3, 1000);
      driver.setSpeed(option.ticksPerFrame);
      let ticks = 0;
      driver.advance(ELAPSED_MS, () => ticks++);
      // Same fixed step size across all speeds.
      expect(driver.stepDurationMs).toBeCloseTo(1000 / 3, 6);
      return ticks;
    });

    expect(counts).toEqual([0, 3, 6, 18]);
  });
});
