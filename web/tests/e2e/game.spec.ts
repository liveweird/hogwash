// E2E smoke tests: the real stack — the WASM engine in the browser, the Vite
// dev server, and the hogwash-api server with a fresh in-memory database.

import { expect, test } from '@playwright/test';

/// Opens a cave and waits until the run driver is live (the canvas is only
/// appended once the session, renderer and runner all exist).
async function startCave(page: import('@playwright/test').Page, caveId: string): Promise<void> {
  await page.locator(`button[data-cave-id="${caveId}"]`).click();
  await expect(page.locator('#canvas-host canvas')).toBeVisible();
}

test('the menu lists the shipped cave catalog', async ({ page }) => {
  await page.goto('/');
  // The shipped catalog: 2 BDCFF samples + 5 BDCFF set-one caves + 16 classic
  // C64 caves at five difficulty levels each.
  await expect(page.locator('.cave-list button')).toHaveCount(87);
  await expect(page.locator('.pack', { hasText: 'Classic C64 Caves' })).toBeVisible();
  await expect(page.locator('.pack', { hasText: 'BDCFF Caves' })).toBeVisible();
});

test('a completed run is verified by the server and reaches the leaderboard', async ({
  page,
}) => {
  await page.goto('/');
  await page.fill('#player-name', 'ABC');
  await startCave(page, 'bdcff-sample-cave');

  // Hold right: the sample cave's diamond sits on solid ground, so however
  // many ticks elapse first, holding right collects it and walks to the open
  // exit. The client submits the recorded replay; the server re-runs it.
  await page.keyboard.down('ArrowRight');
  await expect(page.locator('#overlay h2.win')).toHaveText('Cave completed!');
  await page.keyboard.up('ArrowRight');

  await expect(page.locator('#overlay .verified')).toContainText('Verified by the server');
  await expect(page.locator('.leaderboard td', { hasText: 'ABC' })).toBeVisible();
  // The global high score board closes the overlay, with the run that just
  // ended highlighted as the player's own.
  await expect(page.locator('#overlay .high-scores tr.you')).toContainText('ABC');
});

test('the menu greets with the global high score board', async ({ page }) => {
  await page.goto('/');
  // The board loads with the menu. A fresh database leaves it empty — the
  // heading and the promise are what greet the player.
  await expect(page.locator('#high-scores')).toBeVisible();
  await expect(page.locator('#high-scores .high-scores-heading')).toHaveText('HIGH SCORES');
});

test('P pauses and resumes the run', async ({ page }) => {
  await page.goto('/');
  await startCave(page, 'bdcff-sample-cave');
  await page.keyboard.press('KeyP');
  await expect(page.locator('#hud-paused')).toBeVisible();
  await page.keyboard.press('KeyP');
  await expect(page.locator('#hud-paused')).toBeHidden();
});

test('Escape quits back to the menu', async ({ page }) => {
  await page.goto('/');
  await startCave(page, 'bdcff-sample-cave');
  await page.keyboard.press('Escape');
  await expect(page.locator('#menu')).toBeVisible();
  await expect(page.locator('#game')).toBeHidden();
  // The menu is still the live catalog.
  await expect(page.locator('.cave-list button')).toHaveCount(87);
});

test('Backspace self-destructs the run', async ({ page }) => {
  await page.goto('/');
  await startCave(page, 'bdcff-sample-cave');
  // The abort input detonates the miner on the spot: the run-end overlay
  // reports the failure and nothing is submitted — only verified
  // completions ever reach the leaderboard.
  await page.keyboard.down('Backspace');
  await expect(page.locator('#overlay h2.lose')).toHaveText('Run failed');
  await page.keyboard.up('Backspace');
});

test('a verified completion badges the cave in the menu', async ({ page }) => {
  await page.goto('/');
  await startCave(page, 'bdcff-sample-cave');

  // Complete and verify a run, then quit: the menu re-renders and the cave
  // now carries its server-verified best score.
  await page.keyboard.down('ArrowRight');
  await expect(page.locator('#overlay h2.win')).toHaveText('Cave completed!');
  await page.keyboard.up('ArrowRight');
  await page.locator('#quit').click();

  const badge = page.locator('button[data-cave-id="bdcff-sample-cave"] .cave-best');
  await expect(badge).toContainText('✓ best');
  // The badge is local progression: an untouched cave carries none.
  await expect(page.locator('button[data-cave-id="bdcff-vault"] .cave-best')).toHaveCount(0);
});

test('the cave is drawn from the sprite atlas', async ({ page }) => {
  // The renderer only exists once the atlas sheet has loaded and its manifest
  // validated, so a visible canvas proves the pipeline end to end; the
  // response check proves the sheet was really fetched from the dev server.
  const sheet = page.waitForResponse(
    (response) => response.url().includes('sprites.png') && response.status() === 200,
  );
  await page.goto('/');
  await startCave(page, 'bdcff-sample-cave');
  expect((await sheet).status()).toBe(200);
});

test('arrow keys walk the cave menu', async ({ page }) => {
  await page.goto('/');
  // The menu renders once the WASM engine and the catalog are ready; wait for
  // it before driving the keys.
  await expect(page.locator('.cave-list button').first()).toBeVisible();
  // From no focus, the first arrow lands on the first cave…
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('.cave-list button').first()).toBeFocused();
  // …and walking up from the first wraps to the last…
  await page.keyboard.press('ArrowUp');
  await expect(page.locator('.cave-list button').last()).toBeFocused();
  // …while walking down from the last wraps back to the first.
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('.cave-list button').first()).toBeFocused();
});