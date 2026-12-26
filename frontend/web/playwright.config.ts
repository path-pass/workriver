// The page's tests in real browsers against a daemon of made-up data (e2e/daemon.ts).
// Browsers live in the worktree: PLAYWRIGHT_BROWSERS_PATH=<repo>/.local/pw-browsers.
import { defineConfig, devices } from '@playwright/test'

// In CI: `linux` or `macos`, a part of the project's name, by which the merged report (its JSON
// too, which drops a second system's tags) tells the same test of two systems apart.
const system = process.env.WORKRIVER_E2E_SYSTEM ? `-${process.env.WORKRIVER_E2E_SYSTEM}` : ''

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
  // CI's shards and systems are merged into one report.
  reporter: process.env.CI ? [['line'], ['blob']] : [['list']],
  use: { headless: true, trace: process.env.CI ? 'on-first-retry' : 'off' },
  projects: [
    { name: `chromium${system}`, use: { ...devices['Desktop Chrome'] } },
    { name: `webkit${system}`, use: { ...devices['Desktop Safari'] } },
  ],
})
