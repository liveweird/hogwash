// Unit tests for the API client: URL construction, request shape, and the
// contract's error mapping.

import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  ApiError,
  getCave,
  getHighScores,
  getLeaderboard,
  listCaves,
  submitScore,
} from '../../src/api';
import type { ApiErrorBody, Cave } from '../../src/types';

/// A minimal fetch double: records the request and replies with a canned body.
function stubFetch(body: unknown, init?: ResponseInit): { url: string; request: RequestInit } {
  const recorded = { url: '', request: {} as RequestInit };
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, request?: RequestInit) => {
      recorded.url = String(input);
      recorded.request = request ?? {};
      return new Response(JSON.stringify(body), {
        status: init?.status ?? 200,
        headers: { 'Content-Type': 'application/json' },
      });
    }),
  );
  return recorded;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('listCaves', () => {
  it('requests the whole catalog by default', async () => {
    const recorded = stubFetch({ packs: [], caves: [] });
    await listCaves();
    expect(recorded.url).toBe('/api/v1/caves');
  });

  it('filters by pack when asked', async () => {
    const recorded = stubFetch({ packs: [], caves: [] });
    await listCaves('c64-classic');
    expect(recorded.url).toBe('/api/v1/caves?pack=c64-classic');
  });
});

describe('getCave', () => {
  it('requests the full cave definition', async () => {
    const cave: Cave = {
      caveId: 'bdcff-sample-cave',
      name: 'Sample Cave',
      packId: 'bdcff',
      packName: 'BDCFF Caves',
      difficulty: 'normal',
      width: 6,
      height: 4,
      diamondsRequired: 1,
      caveTimeTicks: 666,
      seed: 0,
      source: { format: 'bdcff', encoding: 'utf8', payload: '[BDCFF]' },
      physics: {
        tickMs: 150,
        pushSuccess: { numerator: 7, denominator: 8 },
        magicWallTimeTicks: 133,
        amoeba: {
          slowGrowthProb: { numerator: 1, denominator: 4 },
          fastGrowthProb: { numerator: 1, denominator: 2 },
          fastGrowthAfterTicks: 300,
          threshold: { numerator: 227, denominator: 256 },
        },
        scoring: { diamondValue: 10, extraDiamondValue: 15, timeBonusPerTick: 0 },
      },
      palette: {
        dirt: '#c06020',
        gem: '#7fd4ff',
        wall: '#8a8a8a',
        player: '#ffd166',
        firefly: '#ffe066',
        butterfly: '#66d9ff',
        amoeba: '#7fce5a',
        exit: '#7fd4ff',
        background: '#101010',
      },
    };
    const recorded = stubFetch(cave);
    const result = await getCave('bdcff-sample-cave');
    expect(recorded.url).toBe('/api/v1/caves/bdcff-sample-cave');
    expect(result.caveId).toBe('bdcff-sample-cave');
    expect(result.physics.tickMs).toBe(150);
  });
});

describe('submitScore', () => {
  it('posts the replay as JSON', async () => {
    const receipt = {
      scoreId: '00000000-0000-0000-0000-000000000000',
      caveId: 'bdcff-sample-cave',
      verified: true,
      score: 10,
      completed: true,
      gemsCollected: 1,
      ticksUsed: 3,
      timeRemainingTicks: 663,
      submittedAt: '2026-12-14T00:00:00Z',
    };
    const recorded = stubFetch(receipt, { status: 201 });
    const result = await submitScore({
      caveId: 'bdcff-sample-cave',
      playerName: 'ROC',
      replay: { inputs: [{ tick: 0, input: { right: true } }] },
    });
    expect(recorded.request.method).toBe('POST');
    expect(JSON.parse(String(recorded.request.body))).toEqual({
      caveId: 'bdcff-sample-cave',
      playerName: 'ROC',
      replay: { inputs: [{ tick: 0, input: { right: true } }] },
    });
    expect(result.verified).toBe(true);
  });
});

describe('getHighScores', () => {
  it('requests the global board with an explicit limit', async () => {
    const recorded = stubFetch({ entries: [] });
    await getHighScores(25);
    expect(recorded.url).toBe('/api/v1/scores?limit=25');
  });

  it('defaults to the top 10', async () => {
    const recorded = stubFetch({ entries: [] });
    await getHighScores();
    expect(recorded.url).toBe('/api/v1/scores?limit=10');
  });
});

describe('getLeaderboard', () => {
  it('requests the top entries with an explicit limit', async () => {
    const recorded = stubFetch({ caveId: 'x', entries: [] });
    await getLeaderboard('x', 25);
    expect(recorded.url).toBe('/api/v1/scores/x?limit=25');
  });

  it('defaults to the top 10', async () => {
    const recorded = stubFetch({ caveId: 'x', entries: [] });
    await getLeaderboard('x');
    expect(recorded.url).toBe('/api/v1/scores/x?limit=10');
  });
});

describe('error mapping', () => {
  it('throws an ApiError carrying the contract code and status', async () => {
    const body: ApiErrorBody = {
      error: { code: 'replay_invalid', message: 'the replay did not complete the cave' },
    };
    stubFetch(body, { status: 422 });
    const error = await submitScore({
      caveId: 'x',
      playerName: 'y',
      replay: { inputs: [] },
    }).catch((err: unknown) => err);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('replay_invalid');
    expect((error as ApiError).status).toBe(422);
    expect((error as ApiError).message).toBe('the replay did not complete the cave');
  });

  it('maps a not-found cave', async () => {
    stubFetch({ error: { code: 'not_found', message: 'cave not found: nope' } }, { status: 404 });
    const error = await getCave('nope').catch((err: unknown) => err);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('not_found');
  });

  it('falls back when the error body is not JSON', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response('<html>oops</html>', { status: 500 })),
    );
    const error = await listCaves().catch((err: unknown) => err);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('internal');
    expect((error as ApiError).status).toBe(500);
  });
});