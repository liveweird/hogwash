// The client's entry point: loads the WASM engine, shows the cave menu, and
// drives one run at a time — ticks, rendering, audio, HUD, and the
// score-submission flow (the server verifies the replay before it counts).

import init, { GameSession } from './wasm/hogwash_wasm.js';

import { ApiError, getCave, getHighScores, getLeaderboard, listCaves, submitScore } from './api';
import { loadAtlas, type Atlas } from './atlas';
import { Sfx, type SfxName } from './audio';
import {
  renderCaveMenu,
  renderHighScores,
  renderRunEnd,
  updateHud,
  type HudRefs,
} from './hud';
import { loadProgress, recordVerifiedRun, storeProgress, type ProgressMap } from './progress';
import { CaveRenderer } from './renderer';
import { GameRunner, isGameKey, type TickResult } from './session';
import type {
  CaveListResponse,
  CoreDeltaEvent,
  CoreSnapshot,
  HighScoreEntry,
  LeaderboardEntry,
  ScoreReceipt,
} from './types';

/// The miner initials used when the menu's input is left empty.
const DEFAULT_PLAYER_NAME = 'ROC';

/// Cleans the initials input to the classic arcade form: up to three A–Z
/// characters, uppercased. An empty result is allowed while typing — the
/// caller decides what an empty name means.
function sanitizeInitials(value: string): string {
  return value
    .toUpperCase()
    .replace(/[^A-Z]/g, '')
    .slice(0, 3);
}

/// Grabs a required element by id.
function must<T extends HTMLElement>(id: string): T {
  const element = document.getElementById(id);
  if (element === null) {
    throw new Error(`missing element #${id}`);
  }
  return element as T;
}

/// The sound cues a tick's events fire (each at most once per tick).
function cuesFor(events: readonly CoreDeltaEvent[], finished: CoreSnapshot | null): SfxName[] {
  const cues = new Set<SfxName>();
  for (const event of events) {
    if (typeof event === 'string') {
      if (event === 'ExitOpened') {
        cues.add('unlock');
      }
      continue;
    }
    if ('DirtDug' in event) cues.add('dig');
    if ('GemCollected' in event) cues.add('gem');
    if ('Explosion' in event) cues.add('explode');
    if ('TileLanded' in event) cues.add('thud');
  }
  if (finished !== null) {
    cues.add(finished.status === 'Completed' ? 'win' : 'lose');
  }
  return [...cues];
}

/// Whether this device gets on-screen touch controls: a coarse pointer or
/// touch events, i.e. phones and tablets rather than desktops.
function hasTouchControls(): boolean {
  return (
    (typeof window.matchMedia === 'function' &&
      window.matchMedia('(pointer: coarse)').matches) ||
    'ontouchstart' in window ||
    navigator.maxTouchPoints > 0
  );
}

/// Runs the client.
async function main(): Promise<void> {
  const status = must<HTMLParagraphElement>('status');
  const menu = must<HTMLElement>('menu');
  const game = must<HTMLElement>('game');
  const hud = must<HTMLElement>('hud');
  const canvasHost = must<HTMLElement>('canvas-host');
  const overlay = must<HTMLElement>('overlay');
  const caveMenu = must<HTMLElement>('cave-menu');
  const highScores = must<HTMLElement>('high-scores');
  const nameInput = must<HTMLInputElement>('player-name');
  // The initials input keeps itself classic as you type: A–Z, three letters.
  nameInput.addEventListener('input', () => {
    const cleaned = sanitizeInitials(nameInput.value);
    if (cleaned !== nameInput.value) {
      nameInput.value = cleaned;
    }
  });
  const touch = must<HTMLElement>('touch');
  const hudPaused = must<HTMLElement>('hud-paused');
  const hudRefs: HudRefs = {
    score: must<HTMLElement>('hud-score'),
    gems: must<HTMLElement>('hud-gems'),
    time: must<HTMLElement>('hud-time'),
  };

  const sfx = new Sfx();

  // ---- load the engine ----------------------------------------------------
  status.textContent = 'loading the engine…';
  try {
    await init();
  } catch {
    status.textContent = 'the engine failed to load — run `just wasm-build` first';
    return;
  }

  // ---- the cave menu ------------------------------------------------------
  status.textContent = '';
  let catalog: CaveListResponse | null = null;
  let progress: ProgressMap = loadProgress();
  try {
    catalog = await listCaves();
  } catch (err) {
    status.textContent =
      err instanceof ApiError
        ? `cannot reach the API server: ${err.message}`
        : 'cannot reach the API server — run `just serve` first';
    return;
  }
  showMenu();

  // ---- one run at a time ---------------------------------------------------
  let runner: GameRunner | null = null;
  let renderer: CaveRenderer | null = null;
  let keyHandler: ((event: KeyboardEvent) => void) | null = null;
  let upHandler: ((event: KeyboardEvent) => void) | null = null;
  let currentCaveId = '';
  let paused = false;

  /// Suspends or resumes the tick loop (and the HUD's paused marker).
  function setPaused(next: boolean): void {
    if (runner === null) {
      return;
    }
    paused = next;
    runner.setPaused(next);
    hudPaused.hidden = !next;
  }

  // Touch controls drive the same held-key path as the keyboard: press() on
  // pointerdown, release on pointerup/cancel. Pointer capture keeps a thumb
  // that slides off a button from sticking its direction down.
  if (hasTouchControls()) {
    for (const button of touch.querySelectorAll<HTMLButtonElement>('button[data-code]')) {
      const code = button.dataset.code ?? '';
      const release = () => runner?.press(code, false);
      button.addEventListener('pointerdown', (event) => {
        event.preventDefault();
        try {
          button.setPointerCapture(event.pointerId);
        } catch {
          // Capture is a nicety; the release paths below still cover it.
        }
        runner?.press(code, true);
      });
      button.addEventListener('pointerup', release);
      button.addEventListener('pointercancel', release);
      button.addEventListener('lostpointercapture', release);
      button.addEventListener('contextmenu', (event) => event.preventDefault());
    }
  }

  /// Shows the cave menu, rendering it fresh from the catalog and the current
  /// progression — so badges reflect any run just finished. The high score
  /// board loads alongside: a failure there is a nicety lost, never a menu
  /// that refuses to appear.
  function showMenu(): void {
    if (catalog !== null) {
      renderCaveMenu(caveMenu, catalog, progress, (caveId) => {
        void startCave(caveId);
      });
    }
    menu.hidden = false;
    void loadHighScores();
  }

  /// Fetches the global high score board and renders it into the menu.
  async function loadHighScores(): Promise<void> {
    try {
      const board = await getHighScores();
      renderHighScores(highScores, board.entries);
      highScores.hidden = false;
    } catch {
      // The board stays as it was; the catalog above is what matters.
    }
  }

  // Menu navigation: the arrow keys walk the cave buttons (wrapping), so the
  // catalog is playable without a mouse; Enter or Space starts the focused
  // cave (native button behaviour). Inert while a run is on screen.
  const menuKeys = (event: KeyboardEvent): void => {
    if (menu.hidden) {
      return;
    }
    if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) {
      return;
    }
    const forward = event.code === 'ArrowDown' || event.code === 'ArrowRight';
    const backward = event.code === 'ArrowUp' || event.code === 'ArrowLeft';
    if (!forward && !backward) {
      return;
    }
    const buttons = [...caveMenu.querySelectorAll<HTMLButtonElement>('button')];
    if (buttons.length === 0) {
      return;
    }
    event.preventDefault();
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const next =
      current < 0
        ? forward
          ? 0
          : buttons.length - 1
        : (current + (forward ? 1 : -1) + buttons.length) % buttons.length;
    const focused = buttons[next];
    if (focused !== undefined) {
      focused.focus();
    }
  };
  window.addEventListener('keydown', menuKeys);

  function stopRun(): void {
    runner?.stop();
    runner = null;
    renderer?.dispose();
    renderer = null;
    if (keyHandler !== null) {
      window.removeEventListener('keydown', keyHandler);
      keyHandler = null;
    }
    if (upHandler !== null) {
      window.removeEventListener('keyup', upHandler);
      upHandler = null;
    }
  }

  async function startCave(caveId: string): Promise<void> {
    stopRun();
    // The initials input is cleaned as you type; cleaning again here keeps a
    // programmatically-set value from slipping through un-sanitised.
    const playerName = sanitizeInitials(nameInput.value) || DEFAULT_PLAYER_NAME;
    currentCaveId = caveId;

    let cave;
    try {
      cave = await getCave(caveId);
    } catch (err) {
      status.textContent = err instanceof ApiError ? err.message : 'cannot load the cave';
      return;
    }

    menu.hidden = true;
    game.hidden = false;
    hud.hidden = false;
    overlay.hidden = true;
    status.textContent = '';
    paused = false;
    hudPaused.hidden = true;
    touch.hidden = !hasTouchControls();

    let session: GameSession;
    try {
      session = new GameSession(JSON.stringify(cave));
    } catch {
      status.textContent = 'the engine rejected the cave definition';
      game.hidden = true;
      hud.hidden = true;
      menu.hidden = false;
      return;
    }

    // The sheet is the artist's contract: a manifest violation or a missing
    // file must surface as a status message, not a dead click handler.
    let atlas: Atlas;
    try {
      atlas = await loadAtlas();
    } catch {
      status.textContent = 'the sprite atlas failed to load';
      game.hidden = true;
      hud.hidden = true;
      menu.hidden = false;
      return;
    }

    renderer = new CaveRenderer(canvasHost, cave, atlas);
    runner = new GameRunner(session, {
      tickMs: cave.physics.tickMs,
      onTick: (result: TickResult) => {
        if (renderer !== null) {
          renderer.applyTick(result.snapshot, result.events);
        }
        const finished = result.snapshot.status !== 'Running' ? result.snapshot : null;
        for (const cue of cuesFor(result.events, finished)) {
          sfx.play(cue);
        }
        updateHud(hudRefs, result.snapshot, cave.physics.tickMs);
      },
      onEnd: (snapshot: CoreSnapshot) => {
        void finishRun(snapshot, playerName);
      },
    });

    keyHandler = (event: KeyboardEvent) => {
      if (event.code === 'Escape') {
        backToMenu();
        return;
      }
      if (event.code === 'KeyP') {
        setPaused(!paused);
        return;
      }
      if (isGameKey(event.code)) {
        event.preventDefault();
        runner?.press(event.code, true);
      }
    };
    upHandler = (event: KeyboardEvent) => {
      if (isGameKey(event.code)) {
        runner?.press(event.code, false);
      }
    };
    window.addEventListener('keydown', keyHandler);
    window.addEventListener('keyup', upHandler);

    runner.start();
  }

  function backToMenu(): void {
    stopRun();
    paused = false;
    game.hidden = true;
    hud.hidden = true;
    hudPaused.hidden = true;
    overlay.hidden = true;
    status.textContent = '';
    showMenu();
  }

  /// The run ended: completed runs are submitted for verification (the server
  /// replays them); failures are simply reported — only verified completions
  /// ever reach the leaderboard.
  async function finishRun(snapshot: CoreSnapshot, playerName: string): Promise<void> {
    const activeRunner = runner;
    stopRun();

    // The overlay owns the screen now: touch controls would overlap it.
    touch.hidden = true;

    if (snapshot.status !== 'Completed' || activeRunner === null) {
      overlay.hidden = false;
      renderRunEnd(overlay, snapshot, null, null, null, null);
      return;
    }

    const submission = {
      caveId: currentCaveId,
      playerName,
      replay: { inputs: activeRunner.replay() },
    };

    let receipt: ScoreReceipt | null = null;
    let leaderboard: LeaderboardEntry[] | null = null;
    let submitError: string | null = null;
    try {
      receipt = await submitScore(submission);
      // The server re-ran the replay and verified the completion: badge the
      // cave locally right away — the leaderboard fetch below may still fail.
      progress = recordVerifiedRun(progress, receipt);
      storeProgress(progress);
      const board = await getLeaderboard(receipt.caveId);
      leaderboard = board.entries;
    } catch (err) {
      submitError = err instanceof ApiError ? err.message : 'the score could not be submitted';
    }

    // The high score board is a separate fetch: a board that fails to load
    // must never misreport a submission the server already verified.
    let highScoresBoard: HighScoreEntry[] | null = null;
    if (receipt !== null) {
      try {
        highScoresBoard = (await getHighScores()).entries;
      } catch {
        // The overlay simply shows no board.
      }
    }

    overlay.hidden = false;
    renderRunEnd(overlay, snapshot, receipt, leaderboard, highScoresBoard, submitError);
  }

  must<HTMLButtonElement>('quit').addEventListener('click', backToMenu);
  must<HTMLButtonElement>('mute').addEventListener('click', (event) => {
    const button = event.currentTarget as HTMLButtonElement;
    sfx.setMuted(!sfx.isMuted());
    button.textContent = sfx.isMuted() ? 'unmute' : 'mute';
  });
}

void main();