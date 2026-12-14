// The page's tests in real browsers against a daemon of made-up data (e2e/daemon.ts).
// Browsers live in the worktree: PLAYWRIGHT_BROWSERS_PATH=<repo>/.local/pw-browsers.
import { defineConfig, devices } from '@playwright/test'

export default defineConfig({
  testDir: 'e2e',
  outputDir: '../../.local/e2e-results',
  fullyParallel: true,
  workers: 4,
  timeout: 60_000,
  // Assertions and polls share the test's remaining time unless the product sets a deadline.
  expect: { timeout: 0 },
  reporter: [['list']],
  use: { headless: true, trace: 'retain-on-failure' },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
})
