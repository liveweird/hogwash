// The typed API client for `contracts/openapi.yaml`.
//
// One function per endpoint; every failure throws [`ApiError`] carrying the
// contract's stable error code, so callers never parse status codes by hand.

import type {
  ApiErrorBody,
  Cave,
  CaveListResponse,
  ErrorCode,
  HighScoresResponse,
  LeaderboardResponse,
  ScoreReceipt,
  ScoreSubmission,
} from './types';

/// The API's base path (the Vite dev server proxies it to hogwash-api).
const BASE = '/api/v1';

/// An API failure, carrying the contract's error shape.
export class ApiError extends Error {
  readonly code: ErrorCode;
  readonly status: number;

  constructor(status: number, body: ApiErrorBody) {
    super(body.error.message);
    this.name = 'ApiError';
    this.code = body.error.code;
    this.status = status;
  }
}

/// Performs one request and decodes the response as JSON.
async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${BASE}${path}`, {
    ...init,
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
  });
  if (!response.ok) {
    let body: ApiErrorBody;
    try {
      body = (await response.json()) as ApiErrorBody;
    } catch {
      body = { error: { code: 'internal', message: response.statusText } };
    }
    throw new ApiError(response.status, body);
  }
  return (await response.json()) as T;
}

/// `GET /api/v1/caves` — every pack and cave (optionally one pack).
export function listCaves(pack?: string): Promise<CaveListResponse> {
  const query = pack === undefined ? '' : `?pack=${encodeURIComponent(pack)}`;
  return request<CaveListResponse>(`/caves${query}`);
}

/// `GET /api/v1/caves/{caveId}` — the full cave definition.
export function getCave(caveId: string): Promise<Cave> {
  return request<Cave>(`/caves/${encodeURIComponent(caveId)}`);
}

/// `POST /api/v1/scores` — submit a run; the server replays and verifies it.
export function submitScore(submission: ScoreSubmission): Promise<ScoreReceipt> {
  return request<ScoreReceipt>('/scores', {
    method: 'POST',
    body: JSON.stringify(submission),
  });
}

/// `GET /api/v1/scores` — the global high score board: the top verified
/// completions across every cave.
export function getHighScores(limit = 10): Promise<HighScoresResponse> {
  return request<HighScoresResponse>(`/scores?limit=${limit}`);
}

/// `GET /api/v1/scores/{caveId}` — the top verified leaderboard entries.
export function getLeaderboard(caveId: string, limit = 10): Promise<LeaderboardResponse> {
  return request<LeaderboardResponse>(
    `/scores/${encodeURIComponent(caveId)}?limit=${limit}`,
  );
}