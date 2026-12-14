// Unit tests for the HUD's pure formatting helpers.

import { describe, expect, it } from 'vitest';

import { formatClock } from '../../src/hud';

describe('formatClock', () => {
  it('formats ticks as a classic M:SS clock', () => {
    // 150 ms per tick: 666 ticks = 99.9 s -> 1:40.
    expect(formatClock(666, 150)).toBe('1:40');
    expect(formatClock(400, 150)).toBe('1:00');
    expect(formatClock(0, 150)).toBe('0:00');
    expect(formatClock(1, 150)).toBe('0:01');
    expect(formatClock(7, 150)).toBe('0:02'); // 1.05 s rounds up.
  });

  it('handles an exact minute boundary', () => {
    // 400 ticks * 150 ms = exactly 60 s.
    expect(formatClock(400, 150)).toBe('1:00');
    // 399 ticks = 59.85 s; the clock rounds up, so it still shows 1:00.
    expect(formatClock(399, 150)).toBe('1:00');
    // 398 ticks = 59.7 s -> 0:60 is never printed; ceil gives 1:00 at 399.
    expect(formatClock(333, 150)).toBe('0:50');
  });
});