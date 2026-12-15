// The DOM layer: the cave menu, the in-run HUD, the high score board, and the
// run-end overlay. Kept deliberately thin — the renderer owns the 3D view,
// this owns the text.

import type { ProgressMap } from './progress';
import type {
  CaveListResponse,
  CoreSnapshot,
  HighScoreEntry,
  LeaderboardEntry,
  ScoreReceipt,
} from './types';

/// Formats a remaining-tick count as the classic `M:SS` clock.
export function formatClock(ticks: number, tickMs: number): string {
  const totalSeconds = Math.ceil((ticks * tickMs) / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${seconds.toString().padStart(2, '0')}`;
}

/// The HUD element references the game screen owns.
export interface HudRefs {
  score: HTMLElement;
  gems: HTMLElement;
  time: HTMLElement;
}

/// Renders the cave-selection menu: one section per pack, one button per cave.
/// Caves with a verified local completion carry a best-score badge.
export function renderCaveMenu(
  host: HTMLElement,
  catalog: CaveListResponse,
  progress: ProgressMap,
  onSelect: (caveId: string) => void,
): void {
  host.replaceChildren();
  for (const pack of catalog.packs) {
    const section = document.createElement('section');
    section.className = 'pack';
    const heading = document.createElement('h2');
    heading.textContent = `${pack.name} (${pack.caveCount})`;
    section.append(heading);
    if (pack.description) {
      const blurb = document.createElement('p');
      blurb.className = 'pack-description';
      blurb.textContent = pack.description;
      section.append(blurb);
    }
    const list = document.createElement('ul');
    list.className = 'cave-list';
    for (const cave of catalog.caves.filter((entry) => entry.packId === pack.packId)) {
      const item = document.createElement('li');
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.caveId = cave.caveId;
      const title = document.createElement('span');
      title.className = 'cave-name';
      title.textContent = cave.name;
      const meta = document.createElement('span');
      meta.className = 'cave-meta';
      meta.textContent = `${cave.difficulty} · ${cave.diamondsRequired} gems · ${formatClock(
        cave.parTimeTicks,
        150,
      )}`;
      button.append(title, meta);
      const record = progress[cave.caveId];
      if (record !== undefined) {
        button.classList.add('cave-done');
        const best = document.createElement('span');
        best.className = 'cave-best';
        best.textContent = `✓ best ${record.bestScore}`;
        button.append(best);
      }
      button.addEventListener('click', () => onSelect(cave.caveId));
      item.append(button);
      list.append(item);
    }
    section.append(list);
    host.append(section);
  }
}

/// Renders the global high score board — the arcade wall of fame: the top
/// verified completions across every cave. The row whose score id matches
/// `highlightScoreId` (the run that just ended, when this is the overlay) is
/// marked as the player's own.
export function renderHighScores(
  host: HTMLElement,
  entries: HighScoreEntry[],
  highlightScoreId: string | null = null,
): void {
  host.replaceChildren();

  const heading = document.createElement('h2');
  heading.className = 'high-scores-heading';
  heading.textContent = 'HIGH SCORES';
  host.append(heading);

  if (entries.length === 0) {
    const empty = document.createElement('p');
    empty.className = 'high-scores-empty';
    empty.textContent = 'No verified runs yet — the board awaits its first completion.';
    host.append(empty);
    return;
  }

  const table = document.createElement('table');
  table.className = 'high-scores';
  const head = table.createTHead().insertRow();
  for (const label of ['Rank', 'Miner', 'Cave', 'Score']) {
    const cell = document.createElement('th');
    cell.textContent = label;
    head.append(cell);
  }
  const body = table.createTBody();
  for (const entry of entries) {
    const row = body.insertRow();
    const isYou = highlightScoreId !== null && entry.scoreId === highlightScoreId;
    if (isYou) {
      row.classList.add('you');
    }
    row.insertCell().textContent = entry.rank.toString();
    const miner = row.insertCell();
    miner.textContent = entry.playerName;
    if (isYou) {
      const you = document.createElement('span');
      you.className = 'you-tag';
      you.textContent = ' (you)';
      miner.append(you);
    }
    row.insertCell().textContent = entry.caveName;
    row.insertCell().textContent = entry.score.toString();
  }
  host.append(table);
}

/// Updates the in-run HUD from a snapshot.
export function updateHud(refs: HudRefs, snapshot: CoreSnapshot, tickMs: number): void {
  refs.score.textContent = snapshot.score.toString();
  refs.gems.textContent = `${snapshot.gems_collected} / ${snapshot.quota}`;
  refs.time.textContent = formatClock(snapshot.time_remaining_ticks, tickMs);
}

/// Renders the run-end overlay: the outcome, the verified receipt (when the
/// run completed and the server accepted it), the per-cave leaderboard, and
/// the global high score board with the just-submitted run highlighted.
export function renderRunEnd(
  host: HTMLElement,
  snapshot: CoreSnapshot,
  receipt: ScoreReceipt | null,
  leaderboard: LeaderboardEntry[] | null,
  highScores: HighScoreEntry[] | null,
  submitError: string | null,
): void {
  host.replaceChildren();

  const heading = document.createElement('h2');
  if (snapshot.status === 'Completed') {
    heading.textContent = 'Cave completed!';
    heading.className = 'win';
  } else {
    heading.textContent = 'Run failed';
    heading.className = 'lose';
  }
  host.append(heading);

  const summary = document.createElement('p');
  summary.textContent = `Score ${snapshot.score} · ${snapshot.gems_collected}/${snapshot.quota} gems · tick ${snapshot.tick}`;
  host.append(summary);

  if (receipt !== null) {
    const verified = document.createElement('p');
    verified.className = 'verified';
    verified.textContent = `Verified by the server — score ${receipt.score}, ${receipt.ticksUsed} ticks.`;
    host.append(verified);
  } else if (submitError !== null) {
    const failure = document.createElement('p');
    failure.className = 'lose';
    failure.textContent = `Score not submitted: ${submitError}`;
    host.append(failure);
  }

  if (leaderboard !== null && leaderboard.length > 0) {
    const table = document.createElement('table');
    table.className = 'leaderboard';
    const head = table.createTHead().insertRow();
    for (const label of ['Rank', 'Miner', 'Score', 'Gems']) {
      const cell = document.createElement('th');
      cell.textContent = label;
      head.append(cell);
    }
    const body = table.createTBody();
    for (const entry of leaderboard) {
      const row = body.insertRow();
      row.insertCell().textContent = entry.rank.toString();
      row.insertCell().textContent = entry.playerName;
      row.insertCell().textContent = entry.score.toString();
      row.insertCell().textContent = entry.gemsCollected.toString();
    }
    host.append(table);
  }

  // The arcade wall of fame closes the overlay: the global board, with the
  // run that just ended (when the server verified it) marked as the player's.
  if (highScores !== null) {
    const board = document.createElement('div');
    board.className = 'high-scores-board';
    renderHighScores(board, highScores, receipt?.scoreId ?? null);
    host.append(board);
  }
}