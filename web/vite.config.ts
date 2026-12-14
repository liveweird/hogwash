/// <reference types="vitest" />
import { defineConfig } from 'vitest/config';

// The web client talks to the API through Vite's dev proxy, so the browser and
// the server share one origin in development (and in the E2E setup).
export default defineConfig({
  server: {
    proxy: {
      '/api': 'http://127.0.0.1:3000',
    },
  },
  test: {
    environment: 'node',
    include: ['tests/unit/**/*.test.ts'],
  },
});