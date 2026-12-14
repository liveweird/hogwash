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
  // The shipped catalog: 2 BDCFF samples + 5 BDCFF set-one caves + 5 C64
  // difficulty levels.
  await expect(page.locator('.cave-list button')).toHaveCount(12);
  await expect(page.locator('.pack', { hasText: 'Classic C64 Caves' })).toBeVisible();
  await expect(page.locator('.pack', { hasText: 'BDCFF Caves' })).toBeVisible();
});

test('a completed run is verified by the server and reaches the leaderboard', async ({
  page,
}) => {
  await page.goto('/');
  await page.fill('#player-name', 'E2E Miner');
  await startCave(page, 'bdcff-sample-cave');

  // Hold right: the sample cave's diamond sits on solid ground, so however
  // many ticks elapse first, holding right collects it and walks to the open
  // exit. The client submits the recorded replay; the server re-runs it.
  await page.keyboard.down('ArrowRight');
  await expect(page.locator('#overlay h2')).toHaveText('Cave completed!');
  await page.keyboard.up('ArrowRight');

  await expect(page.locator('#overlay .verified')).toContainText('Verified by the server');
  await expect(page.locator('.leaderboard td', { hasText: 'E2E Miner' })).toBeVisible();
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
  await expect(page.locator('.cave-list button')).toHaveCount(12);
});