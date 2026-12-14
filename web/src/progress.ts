// Local progression: which caves this browser has verified completing, and
// the best score recorded for each. The server stays the source of truth for
// the leaderboard; this module only remembers what *this* player has seen,
// so the menu can badge completed caves.
//
// Only server-verified completions are recorded — a run the server has not
// re-run never counts, however it ended locally.

import type { ScoreReceipt } from './types';

/// What the menu badges for one cave: the best server-verified score, and
/// when the latest verified completion was submitted.
export interface CaveRecord {
  /// The highest verified score for the cave.
  bestScore: number;
  /// The `submittedAt` timestamp of the latest verified completion.
  completedAt: string;
}

/// Progress keyed by cave id.
export type ProgressMap = Record<string, CaveRecord>;

/// The localStorage key progression survives sessions under.
const PROGRESS_STORAGE_KEY = 'hogwash:progress';

/// Reads the stored progression. Storage is optional (private windows,
/// sandboxed frames) and the payload is untrusted: anything malformed simply
/// reads as "no progress yet".
export function loadProgress(): ProgressMap {
  try {
    if (typeof localStorage === 'undefined') {
      return {};
    }
    const raw = localStorage.getItem(PROGRESS_STORAGE_KEY);
    if (raw === null) {
      return {};
    }
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
      return {};
    }
    const progress: ProgressMap = {};
    for (const [caveId, record] of Object.entries(parsed)) {
      if (
        typeof record === 'object' &&
        record !== null &&
        typeof (record as CaveRecord).bestScore === 'number' &&
        typeof (record as CaveRecord).completedAt === 'string'
      ) {
        progress[caveId] = {
          bestScore: (record as CaveRecord).bestScore,
          completedAt: (record as CaveRecord).completedAt,
        };
      }
    }
    return progress;
  } catch {
    return {};
  }
}

/// Records one run's receipt, returning a new map — the input is never
/// mutated. Unverified or incomplete receipts change nothing; a verified
/// completion keeps the higher of the old and new best score.
export function recordVerifiedRun(progress: ProgressMap, receipt: ScoreReceipt): ProgressMap {
  if (!receipt.verified || !receipt.completed) {
    return progress;
  }
  const existing = progress[receipt.caveId];
  const bestScore =
    existing === undefined ? receipt.score : Math.max(existing.bestScore, receipt.score);
  return {
    ...progress,
    [receipt.caveId]: { bestScore, completedAt: receipt.submittedAt },
  };
}

/// Writes the progression, if storage is available at all.
export function storeProgress(progress: ProgressMap): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(PROGRESS_STORAGE_KEY, JSON.stringify(progress));
    }
  } catch {
    // Storage unavailable: progression just won't survive this session.
  }
}