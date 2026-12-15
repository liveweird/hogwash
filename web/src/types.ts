// The wire types, in the two dialects the client speaks:
//
// - the **contract** types (camelCase) mirror `contracts/openapi.yaml` — the
//   HTTP API's source of truth. Keep them in lockstep with the contract; the
//   Rust side is drift-tested by `crates/hogwash-api/tests/contract.rs`.
// - the **core** types (snake_case) mirror what the WASM bridge exports: the
//   `hogwash-core` domain's own serde format (`Snapshot`, `DeltaEvent`).

// ------------------------------------------------------------- the contract --

export type Difficulty = 'easy' | 'normal' | 'hard' | 'expert';

export type CaveSourceFormat = 'bdcff' | 'c64';

export type SourceEncoding = 'utf8' | 'base64';

export interface CavePack {
  packId: string;
  name: string;
  description?: string | null;
  caveCount: number;
}

export interface CaveSummary {
  caveId: string;
  name: string;
  packId: string;
  packName: string;
  difficulty: Difficulty;
  source: CaveSourceFormat;
  width: number;
  height: number;
  diamondsRequired: number;
  parTimeTicks: number;
}

export interface CaveListResponse {
  packs: CavePack[];
  caves: CaveSummary[];
}

export interface Chance {
  numerator: number;
  denominator: number;
}

export interface AmoebaParams {
  slowGrowthProb: Chance;
  fastGrowthProb: Chance;
  fastGrowthAfterTicks: number;
  threshold: Chance;
}

export interface ScoringParams {
  diamondValue: number;
  extraDiamondValue: number;
  timeBonusPerTick: number;
}

export interface PhysicsParams {
  tickMs: number;
  pushSuccess: Chance;
  magicWallTimeTicks: number;
  amoeba: AmoebaParams;
  scoring: ScoringParams;
}

export interface PaletteHints {
  dirt: string;
  gem: string;
  wall: string;
  player: string;
  firefly: string;
  butterfly: string;
  amoeba: string;
  exit: string;
  background: string;
}

export interface CaveSourceInfo {
  format: CaveSourceFormat;
  encoding: SourceEncoding;
  payload: string;
}

export interface Cave {
  caveId: string;
  name: string;
  packId: string;
  packName: string;
  difficulty: Difficulty;
  width: number;
  height: number;
  diamondsRequired: number;
  caveTimeTicks: number;
  seed: number;
  source: CaveSourceInfo;
  physics: PhysicsParams;
  palette: PaletteHints;
}

export interface InputFlags {
  up?: boolean;
  down?: boolean;
  left?: boolean;
  right?: boolean;
  action?: boolean;
  /** The abort button: the manual self-destruct — the miner detonates in place and the run ends. */
  selfDestruct?: boolean;
}

export interface ReplayInput {
  tick: number;
  input: InputFlags;
}

export interface Replay {
  inputs: ReplayInput[];
}

export interface ScoreSubmission {
  caveId: string;
  playerName: string;
  replay: Replay;
}

export interface ScoreReceipt {
  scoreId: string;
  caveId: string;
  verified: boolean;
  score: number;
  completed: boolean;
  gemsCollected: number;
  ticksUsed: number;
  timeRemainingTicks: number;
  submittedAt: string;
}

export interface LeaderboardEntry {
  rank: number;
  playerName: string;
  score: number;
  completed: boolean;
  gemsCollected: number;
  submittedAt: string;
}

export interface LeaderboardResponse {
  caveId: string;
  entries: LeaderboardEntry[];
}

export interface HighScoreEntry {
  rank: number;
  scoreId: string;
  caveId: string;
  /** The cave's display name; the cave id when the cave is gone. */
  caveName: string;
  playerName: string;
  score: number;
  gemsCollected: number;
  submittedAt: string;
}

export interface HighScoresResponse {
  entries: HighScoreEntry[];
}

export type ErrorCode = 'bad_request' | 'not_found' | 'replay_invalid' | 'internal';

export interface ApiErrorDetail {
  code: ErrorCode;
  message: string;
  details?: Record<string, unknown> | null;
}

export interface ApiErrorBody {
  error: ApiErrorDetail;
}

// ------------------------------------------------------- the core (WASM) --

export interface CorePoint {
  x: number;
  y: number;
}

export type CoreTile =
  | 'Empty'
  | 'Dirt'
  | 'Boulder'
  | 'Diamond'
  | 'FallingBoulder'
  | 'FallingDiamond'
  | 'Brick'
  | 'Steel'
  | 'Magic'
  | 'Exit';

export type CoreDirection = 'Up' | 'Down' | 'Left' | 'Right';

export type CoreEnemyKind = 'Firefly' | 'Butterfly';

export interface CorePlayer {
  pos: CorePoint;
  facing: CoreDirection;
}

export interface CoreEnemy {
  kind: CoreEnemyKind;
  pos: CorePoint;
  facing: CoreDirection;
}

export interface CoreAmoebaCell {
  pos: CorePoint;
  timer: number;
}

export type CoreRunStatus = 'Running' | 'Completed' | 'Failed';

export interface CoreSnapshot {
  tick: number;
  grid: CoreTile[];
  player: CorePlayer;
  enemies: CoreEnemy[];
  amoeba: CoreAmoebaCell[];
  gems_collected: number;
  quota: number;
  exit_open: boolean;
  time_remaining_ticks: number;
  score: number;
  status: CoreRunStatus;
}

export type CoreExplosionKind = 'ToEmpty' | 'ToDiamonds';

/// One tick's worth of change, in the core's serde format: struct variants are
/// `{VariantName: { … }}` objects; the unit variant `ExitOpened` is the bare
/// string `"ExitOpened"`.
export type CoreDeltaEvent =
  | { PlayerMoved: { from: CorePoint; to: CorePoint } }
  | { TileMoved: { from: CorePoint; to: CorePoint; tile: CoreTile } }
  | { TileLanded: { at: CorePoint; tile: CoreTile } }
  | { DirtDug: { at: CorePoint } }
  | { GemCollected: { at: CorePoint } }
  | { Explosion: { at: CorePoint; kind: CoreExplosionKind } }
  | { AmoebaGrew: { at: CorePoint } }
  | { AmoebaConverted: { cells: CorePoint[]; into: CoreTile } }
  | { MagicWallTransformed: { at: CorePoint; from: CoreTile; to: CoreTile } }
  | { EnemyMoved: { kind: CoreEnemyKind; from: CorePoint; to: CorePoint } }
  | 'ExitOpened'
  | { RunFinished: { completed: boolean } };