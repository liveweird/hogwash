// Captures docs/screenshot.png: the game mid-run in headless Chromium.
//
// Brings up the full stack exactly like the E2E tests (scripts/e2e-up.sh:
// the API with a fresh in-memory database + the Vite dev server), opens the
// classic C64 cave and screenshots the opening moment.
//
// Usage (from web/):  npm run screenshot

import { spawn } from 'node:child_process';
import { setTimeout as delay } from 'node:timers/promises';

import { chromium } from '@playwright/test';

const repoRoot = new URL('../..', import.meta.url).pathname;
const devUrl = 'http://127.0.0.1:5173/';

// ---- bring up the stack ----------------------------------------------------
const stack = spawn('bash', ['scripts/e2e-up.sh'], { cwd: repoRoot, stdio: 'ignore' });

for (let attempt = 0; attempt < 240; attempt += 1) {
  try {
    const response = await fetch(devUrl);
    if (response.ok) {
      break;
    }
  } catch {
    // The dev server is not up yet.
  }
  await delay(500);
}

// ---- play a couple of seconds ----------------------------------------------
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  const consoleErrors = [];
  page.on('console', (message) => {
    if (message.type() === 'error') {
      consoleErrors.push(message.text());
    }
  });
  page.on('pageerror', (error) => consoleErrors.push(String(error)));

  await page.goto(devUrl);
  await page.fill('#player-name', 'Rockford');

  // The classic C64 cave: big (40x22), long (1000 ticks), and the miner
  // starts in the top-left pocket — a calm, safe moment to capture. No input
  // is sent: the shot is the cave itself, not a gameplay manoeuvre.
  await page.locator('button[data-cave-id="c64-cave-01-level-1"]').click();
  await page.locator('#canvas-host canvas').waitFor({ timeout: 30_000 });
  await delay(1200);

  const screenshotPath = new URL('../../docs/screenshot.png', import.meta.url).pathname;
  await page.screenshot({ path: screenshotPath });

  if (consoleErrors.length > 0) {
    throw new Error(`the page logged errors: ${consoleErrors.join('; ')}`);
  }
  console.log(`wrote ${screenshotPath}`);
} finally {
  await browser.close();
  stack.kill('SIGTERM');
  await delay(500);
}