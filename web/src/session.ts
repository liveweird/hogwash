// The run driver: owns the WASM session's tick cadence, maps held keyboard
// state to input flags, and records the run as a contract replay.
//
// The WASM `GameSession` is consumed through the [`LogicSession`] interface
// (which it satisfies structurally), so the runner is unit-testable with an
// in-memory fake — no WASM needed.

import type { CoreDeltaEvent, CoreSnapshot, InputFlags, ReplayInput } from './types';

/// The default logic tick: 150 ms, the classic cadence.
export const DEFAULT_TICK_MS = 150;

/// The slice of the WASM session the runner needs. `GameSession` (from
/// `hogwash_wasm`) satisfies this structurally.
export interface LogicSession {
  /** Queues the next tick's input (the contract's `InputFlags` as JSON). */
  apply_input(input_json: string): void;
  /** Advances one logic tick; returns the tick's events as a JSON array. */
  step(): string;
  /** A full snapshot of the current state, as JSON. */
  snapshot(): string;
  /** The 0-based logic tick reached so far. */
  tick(): number;
  /** Whether the run is still in progress. */
  is_running(): boolean;
}

/// What one tick produced.
export interface TickResult {
  snapshot: CoreSnapshot;
  events: CoreDeltaEvent[];
}

/// Maps a held keyboard `code` onto the input flags it holds.
const KEY_FLAGS: ReadonlyMap<string, keyof InputFlags> = new Map([
  ['ArrowUp', 'up'],
  ['KeyW', 'up'],
  ['ArrowDown', 'down'],
  ['KeyS', 'down'],
  ['ArrowLeft', 'left'],
  ['KeyA', 'left'],
  ['ArrowRight', 'right'],
  ['KeyD', 'right'],
  ['KeyZ', 'action'],
  ['KeyX', 'action'],
  ['Space', 'action'],
  ['Backspace', 'selfDestruct'],
]);

/// Whether a keyboard `code` drives the game at all.
export function isGameKey(code: string): boolean {
  return KEY_FLAGS.has(code);
}

/// The input flags held by the given keyboard `codes`.
export function flagsFromHeld(codes: ReadonlySet<string>): InputFlags {
  const flags: InputFlags = {};
  for (const code of codes) {
    const flag = KEY_FLAGS.get(code);
    if (flag !== undefined) {
      flags[flag] = true;
    }
  }
  return flags;
}

/// Whether an input holds any button at all.
export function hasAnyFlag(flags: InputFlags): boolean {
  return Boolean(
    flags.up || flags.down || flags.left || flags.right || flags.action || flags.selfDestruct,
  );
}

/// Options for a [`GameRunner`].
export interface RunnerOptions {
  /** Milliseconds per logic tick (default [`DEFAULT_TICK_MS`]). */
  tickMs?: number;
  /** Called after every tick with the tick's snapshot and events. */
  onTick?: (result: TickResult) => void;
  /** Called once, when the run ends (completion, failure or timeout). */
  onEnd?: (snapshot: CoreSnapshot) => void;
}

/// Drives one run: a logic tick every `tickMs`, the input held at that moment,
/// and the run recorded as a replay the API can verify.
///
/// Input is sampled once per tick, so a press that starts *and* ends between
/// two ticks would otherwise be lost — the runner latches every press until
/// the next tick consumes it, which keeps quick taps as reliable as held keys.
export class GameRunner {
  private readonly session: LogicSession;
  private readonly tickMs: number;
  private readonly onTick?: (result: TickResult) => void;
  private readonly onEnd?: (snapshot: CoreSnapshot) => void;

  private readonly held = new Set<string>();
  /// Presses since the last tick — the latch that saves sub-tick taps.
  private readonly pending = new Set<string>();
  private readonly recorded: ReplayInput[] = [];
  private timer: ReturnType<typeof setInterval> | null = null;
  private started = false;
  private paused = false;
  private finished = false;

  constructor(session: LogicSession, options: RunnerOptions = {}) {
    this.session = session;
    this.tickMs = options.tickMs ?? DEFAULT_TICK_MS;
    this.onTick = options.onTick;
    this.onEnd = options.onEnd;
  }

  /// Milliseconds per logic tick.
  tickDuration(): number {
    return this.tickMs;
  }

  /// Marks a keyboard `code` as held (or released, when `down` is false). A
  /// press is latched until the next tick even if the key is released first.
  press(code: string, down: boolean): void {
    if (!isGameKey(code)) {
      return;
    }
    if (down) {
      this.held.add(code);
      this.pending.add(code);
    } else {
      this.held.delete(code);
    }
  }

  /// Begins the tick loop. Idempotent.
  start(): void {
    if (this.timer !== null || this.finished || this.paused) {
      return;
    }
    this.started = true;
    this.timer = setInterval(() => this.tick(), this.tickMs);
  }

  /// Whether the tick loop is suspended (see [`GameRunner.setPaused`]).
  isPaused(): boolean {
    return this.paused;
  }

  /// Suspends (or resumes) the tick loop without losing the run: the recorded
  /// replay and the held keys survive a pause. A finished run ignores it, and
  /// [`GameRunner.start`] stays asleep while paused.
  setPaused(paused: boolean): void {
    if (this.finished) {
      return;
    }
    this.paused = paused;
    if (paused) {
      if (this.timer !== null) {
        clearInterval(this.timer);
        this.timer = null;
      }
    } else if (this.started && this.timer === null) {
      this.timer = setInterval(() => this.tick(), this.tickMs);
    }
  }

  /// Stops the tick loop (the run keeps its recorded state).
  stop(): void {
    if (this.timer !== null) {
      clearInterval(this.timer);
      this.timer = null;
    }
  }

  /// The run recorded so far, as the contract's replay inputs.
  replay(): ReplayInput[] {
    return this.recorded.map((input) => ({ tick: input.tick, input: { ...input.input } }));
  }

  /// Advances exactly one logic tick: applies the held input plus anything
  /// latched since the last tick, collects the snapshot and events, records
  /// the run, and notifies the listeners. When the run ends, the loop stops
  /// and [`RunnerOptions.onEnd`] fires once.
  tick(): void {
    if (this.finished || this.paused) {
      return;
    }
    // Held keys keep applying every tick; latched taps apply exactly once —
    // the union of the two is this tick's input.
    const codes = new Set(this.held);
    for (const code of this.pending) {
      codes.add(code);
    }
    this.pending.clear();
    const flags = flagsFromHeld(codes);
    // The tick the input is applied to is the tick counter *before* stepping.
    const tick = this.session.tick();
    this.session.apply_input(JSON.stringify(flags));
    const events = JSON.parse(this.session.step()) as CoreDeltaEvent[];
    const snapshot = JSON.parse(this.session.snapshot()) as CoreSnapshot;

    if (hasAnyFlag(flags)) {
      this.recorded.push({ tick, input: flags });
    }

    this.onTick?.({ snapshot, events });

    if (!this.session.is_running()) {
      this.finished = true;
      this.stop();
      this.onEnd?.(snapshot);
    }
  }
}