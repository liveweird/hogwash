import { defineConfig } from '@playwright/test';

// The E2E smoke tests run the real stack: the hogwash-api server (with a
// fresh in-memory database) behind the Vite dev server's /api proxy.
export default defineConfig({
  testDir: './tests/e2e',
  timeout: 60_000,
  expect: { timeout: 15_000 },
  use: {
    baseURL: 'http://127.0.0.1:5173',
  },
  webServer: {
    command: 'bash ../scripts/e2e-up.sh',
    url: 'http://127.0.0.1:5173',
    reuseExistingServer: true,
    timeout: 120_000,
    stdout: 'ignore',
    stderr: 'pipe',
  },
});