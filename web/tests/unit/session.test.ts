// Unit tests for the run driver: input mapping, the tick loop, and the
// replay recording the server verifies.

import { describe, expect, it, vi } from 'vitest';

import {
  DEFAULT_TICK_MS,
  GameRunner,
  flagsFromHeld,
  hasAnyFlag,
  isGameKey,
  type LogicSession,
  type TickResult,
} from '../../src/session';
import type { CoreSnapshot } from '../../src/types';

/// An in-memory stand-in for the WASM session: counts ticks, ends on demand.
class FakeSession implements LogicSession {
  readonly inputs: string[] = [];
  private ticks = 0;
  private running = true;

  apply_input(input_json: string): void {
    this.inputs.push(input_json);
  }

  step(): string {
    this.ticks += 1;
    return '[]';
  }

  snapshot(): string {
    const snapshot: CoreSnapshot = {
      tick: this.ticks,
      grid: [],
      player: { pos: { x: 0, y: 0 }, facing: 'Right' },
      enemies: [],
      amoeba: [],
      gems_collected: 0,
      quota: 0,
      exit_open: false,
      time_remaining_ticks: 100 - this.ticks,
      score: this.ticks,
      status: this.running ? 'Running' : 'Completed',
    };
    return JSON.stringify(snapshot);
  }

  tick(): number {
    return this.ticks;
  }

  is_running(): boolean {
    return this.running;
  }

  end(): void {
    this.running = false;
  }
}

describe('input mapping', () => {
  it('maps arrows, WASD and the action keys', () => {
    expect(flagsFromHeld(new Set(['ArrowRight']))).toEqual({ right: true });
    expect(flagsFromHeld(new Set(['KeyW']))).toEqual({ up: true });
    expect(flagsFromHeld(new Set(['KeyS']))).toEqual({ down: true });
    expect(flagsFromHeld(new Set(['KeyA']))).toEqual({ left: true });
    expect(flagsFromHeld(new Set(['KeyD']))).toEqual({ right: true });
    expect(flagsFromHeld(new Set(['Space']))).toEqual({ action: true });
    expect(flagsFromHeld(new Set(['KeyZ']))).toEqual({ action: true });
    expect(flagsFromHeld(new Set(['Backspace']))).toEqual({ selfDestruct: true });
  });

  it('combines held keys and ignores unknown ones', () => {
    const flags = flagsFromHeld(new Set(['ArrowRight', 'KeyZ', 'KeyQ']));
    expect(flags).toEqual({ right: true, action: true });
    expect(isGameKey('KeyQ')).toBe(false);
    expect(isGameKey('ArrowUp')).toBe(true);
  });

  it('detects empty inputs', () => {
    expect(hasAnyFlag({})).toBe(false);
    expect(hasAnyFlag({ action: true })).toBe(true);
    expect(hasAnyFlag({ selfDestruct: true })).toBe(true);
  });
});

describe('GameRunner', () => {
  it('defaults to the classic 150 ms tick', () => {
    const runner = new GameRunner(new FakeSession());
    expect(runner.tickDuration()).toBe(DEFAULT_TICK_MS);
    expect(DEFAULT_TICK_MS).toBe(150);
  });

  it('applies the held input each tick and notifies the listeners', () => {
    const session = new FakeSession();
    const seen: TickResult[] = [];
    const runner = new GameRunner(session, {
      tickMs: 150,
      onTick: (result) => seen.push(result),
    });
    runner.press('ArrowRight', true);
    runner.tick();
    runner.tick();

    expect(session.inputs).toEqual(['{"right":true}', '{"right":true}']);
    expect(seen).toHaveLength(2);
    expect(seen[1]?.snapshot.tick).toBe(2);
  });

  it('records only non-empty inputs, in strictly increasing tick order', () => {
    const session = new FakeSession();
    const runner = new GameRunner(session, { tickMs: 150 });
    runner.tick(); // tick 0: nothing held — not recorded.
    runner.press('ArrowRight', true);
    runner.tick(); // tick 1: right.
    runner.tick(); // tick 2: right.
    runner.press('ArrowRight', false);
    runner.press('KeyZ', true);
    runner.tick(); // tick 3: action.

    const replay = runner.replay();
    expect(replay.map((input) => input.tick)).toEqual([1, 2, 3]);
    expect(replay[0]?.input).toEqual({ right: true });
    expect(replay[2]?.input).toEqual({ action: true });
    // Strictly increasing — the contract's replay requirement.
    for (let i = 1; i < replay.length; i += 1) {
      expect(replay[i]!.tick).toBeGreaterThan(replay[i - 1]!.tick);
    }
  });

  it('fires onEnd once and stops ticking when the run ends', () => {
    const session = new FakeSession();
    const seen: { ended: CoreSnapshot | null; ticks: number } = { ended: null, ticks: 0 };
    const runner = new GameRunner(session, {
      tickMs: 150,
      onTick: () => {
        seen.ticks += 1;
      },
      onEnd: (snapshot) => {
        seen.ended = snapshot;
      },
    });
    session.end();
    runner.tick();
    runner.tick(); // The runner stopped itself after the first tick.

    expect(seen.ended).not.toBeNull();
    expect(seen.ended?.status).toBe('Completed');
    expect(seen.ticks).toBe(1);
  });

  it('pauses and resumes the tick loop without losing the run', () => {
    vi.useFakeTimers();
    try {
      const session = new FakeSession();
      let ticks = 0;
      const runner = new GameRunner(session, {
        tickMs: 150,
        onTick: () => {
          ticks += 1;
        },
      });
      runner.start();
      vi.advanceTimersByTime(300); // two ticks.
      expect(ticks).toBe(2);

      runner.setPaused(true);
      expect(runner.isPaused()).toBe(true);
      vi.advanceTimersByTime(600); // suspended: nothing ticks.
      expect(ticks).toBe(2);
      runner.tick(); // manual ticks are suspended too.
      expect(ticks).toBe(2);

      runner.setPaused(false);
      vi.advanceTimersByTime(150);
      expect(ticks).toBe(3);
      expect(runner.isPaused()).toBe(false);

      // A paused runner stays asleep through start().
      runner.setPaused(true);
      runner.start();
      vi.advanceTimersByTime(300);
      expect(ticks).toBe(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it('ignores presses of keys that do not drive the game', () => {
    const session = new FakeSession();
    const runner = new GameRunner(session, { tickMs: 150 });
    runner.press('KeyQ', true);
    runner.tick();
    expect(session.inputs).toEqual(['{}']);
  });

  it('latches a tap that starts and ends between two ticks', () => {
    // The smoothness fix: a quick tap shorter than one tick used to be
    // sampled away between ticks and lost. The latch applies it once.
    const session = new FakeSession();
    const runner = new GameRunner(session, { tickMs: 150 });
    runner.press('ArrowRight', true);
    runner.press('ArrowRight', false); // released before the next tick
    runner.tick();
    runner.tick(); // the held key is gone: nothing applies.

    expect(session.inputs).toEqual(['{"right":true}', '{}']);
    const replay = runner.replay();
    expect(replay).toHaveLength(1);
    expect(replay[0]?.input).toEqual({ right: true });
  });

  it('latches every key pressed between two ticks, once each', () => {
    const session = new FakeSession();
    const runner = new GameRunner(session, { tickMs: 150 });
    runner.press('KeyZ', true);
    runner.press('KeyZ', false);
    runner.press('ArrowLeft', true);
    runner.press('ArrowLeft', false);
    runner.tick();

    // Both latched taps land in the one tick (key order is not stable).
    expect(session.inputs).toHaveLength(1);
    expect(JSON.parse(session.inputs[0] ?? '{}')).toEqual({ left: true, action: true });
  });

  it('keeps a held key applying on every tick after the latch', () => {
    const session = new FakeSession();
    const runner = new GameRunner(session, { tickMs: 150 });
    runner.press('ArrowDown', true); // held across all three ticks
    runner.tick();
    runner.tick();
    runner.tick();

    expect(session.inputs).toEqual(['{"down":true}', '{"down":true}', '{"down":true}']);
  });
});