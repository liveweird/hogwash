// Unit tests for the local progression: the pure record-keeping rules and
// the storage wrappers' behaviour when storage is unavailable (the node test
// environment has no localStorage, which is exactly the degraded case).

import { describe, expect, it } from 'vitest';

import { loadProgress, recordVerifiedRun, storeProgress, type ProgressMap } from '../../src/progress';
import type { ScoreReceipt } from '../../src/types';

/// A plausible server receipt; tests override what they pin.
function receipt(overrides: Partial<ScoreReceipt> = {}): ScoreReceipt {
  return {
    scoreId: 'score-1',
    caveId: 'bdcff-sample-cave',
    verified: true,
    score: 10,
    completed: true,
    gemsCollected: 3,
    ticksUsed: 40,
    timeRemainingTicks: 160,
    submittedAt: '2026-12-14T12:00:00Z',
    ...overrides,
  };
}

describe('recordVerifiedRun', () => {
  it('records a verified completion with its best score', () => {
    const next = recordVerifiedRun({}, receipt());
    expect(next['bdcff-sample-cave']).toEqual({
      bestScore: 10,
      completedAt: '2026-12-14T12:00:00Z',
    });
  });

  it('keeps the higher score when a later run is worse', () => {
    const once = recordVerifiedRun({}, receipt({ score: 25 }));
    const twice = recordVerifiedRun(once, receipt({ score: 20 }));
    expect(twice['bdcff-sample-cave']?.bestScore).toBe(25);
  });

  it('raises the best score when a later run is better', () => {
    const once = recordVerifiedRun({}, receipt({ score: 20 }));
    const twice = recordVerifiedRun(once, receipt({ score: 42 }));
    expect(twice['bdcff-sample-cave']?.bestScore).toBe(42);
  });

  it('ignores an unverified receipt', () => {
    expect(recordVerifiedRun({}, receipt({ verified: false }))).toEqual({});
  });

  it('ignores an incomplete receipt', () => {
    expect(recordVerifiedRun({}, receipt({ completed: false }))).toEqual({});
  });

  it('never mutates the input map', () => {
    const before: ProgressMap = { 'other-cave': { bestScore: 7, completedAt: 'x' } };
    const snapshot = JSON.stringify(before);
    recordVerifiedRun(before, receipt());
    expect(JSON.stringify(before)).toBe(snapshot);
  });

  it('keys records by the cave the server echoed', () => {
    const next = recordVerifiedRun({}, receipt({ caveId: 'bdcff-vault' }));
    expect(Object.keys(next)).toEqual(['bdcff-vault']);
  });
});

describe('loadProgress / storeProgress', () => {
  it('degrades to empty progress when storage is unavailable', () => {
    // The node test environment has no localStorage: the wrappers must not
    // throw and must simply report (and keep) nothing.
    expect(loadProgress()).toEqual({});
    storeProgress({ 'bdcff-sample-cave': { bestScore: 10, completedAt: 'x' } });
    expect(loadProgress()).toEqual({});
  });
});