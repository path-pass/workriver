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
  // In CI a failed test is run once more, with its trace kept; one that passes then is flaky:
  // named by the run, no failure (.github/workflows/suite.yml). Never on a developer's machine.
  retries: process.env.CI ? 1 : 0,
  // CI's shards and systems are merged into one report; the tag tells its systems apart.
  reporter: process.env.CI ? [['line'], ['blob']] : [['list']],
  tag: process.env.WORKRIVER_E2E_SYSTEM ? `@${process.env.WORKRIVER_E2E_SYSTEM}` : undefined,
  use: { headless: true, trace: process.env.CI ? 'on-first-retry' : 'off' },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
})
