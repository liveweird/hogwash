// The DOM layer: the cave menu, the in-run HUD, and the run-end overlay.
// Kept deliberately thin — the renderer owns the 3D view, this owns the text.

import type { ProgressMap } from './progress';
import type {
  CaveListResponse,
  CoreSnapshot,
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

/// Updates the in-run HUD from a snapshot.
export function updateHud(refs: HudRefs, snapshot: CoreSnapshot, tickMs: number): void {
  refs.score.textContent = snapshot.score.toString();
  refs.gems.textContent = `${snapshot.gems_collected} / ${snapshot.quota}`;
  refs.time.textContent = formatClock(snapshot.time_remaining_ticks, tickMs);
}

/// Renders the run-end overlay: the outcome, the verified receipt (when the
/// run completed and the server accepted it), and the leaderboard.
export function renderRunEnd(
  host: HTMLElement,
  snapshot: CoreSnapshot,
  receipt: ScoreReceipt | null,
  leaderboard: LeaderboardEntry[] | null,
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
}