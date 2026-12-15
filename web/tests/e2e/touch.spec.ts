// E2E for the on-screen touch controls: on a touch-enabled page the d-pad and
// action button appear, and holding a d-pad button drives the same input path
// as the keyboard — long-pressing right completes the sample cave.

import { expect, test } from '@playwright/test';

test.use({ hasTouch: true });

test('touch controls appear and play a run', async ({ page }) => {
  await page.goto('/');
  await page.locator('button[data-cave-id="bdcff-sample-cave"]').click();
  await expect(page.locator('#canvas-host canvas')).toBeVisible();
  await expect(page.locator('#touch')).toBeVisible();

  const right = page.locator('#touch button[data-code="ArrowRight"]');
  await right.dispatchEvent('pointerdown');
  // The sample cave completes in three ticks (~450 ms) of held right.
  await expect(page.locator('#overlay h2.win')).toHaveText('Cave completed!', {
    timeout: 10_000,
  });
  await right.dispatchEvent('pointerup');
});

test('the abort button self-destructs the run', async ({ page }) => {
  await page.goto('/');
  await page.locator('button[data-cave-id="bdcff-sample-cave"]').click();
  await expect(page.locator('#canvas-host canvas')).toBeVisible();

  // The on-screen abort drives the same held-key path as Backspace: the
  // miner detonates and the run-end overlay reports the failure.
  const abort = page.locator('#touch-abort');
  await abort.dispatchEvent('pointerdown');
  await expect(page.locator('#overlay h2.lose')).toHaveText('Run failed');
  await abort.dispatchEvent('pointerup');
});