// The page's measurements (perf.md 5; page.md 15): `pnpm exec playwright test -c perf/perf.config.ts`.
// They run one at a time, against one daemon serving PERF_DATA (a seeded directory, `year` for
// the tiers) with PERF_BINARY. Set PERF_DIAGNOSTIC=1 for smaller data (a copy of `small` by default).
import { defineConfig, devices } from '@playwright/test'

export default defineConfig({
  testDir: '.',
  globalSetup: './requiredData.ts',
  testMatch: /.*\.perf\.ts$/,
  outputDir: '../../../.local/perf/results',
  workers: 1,
  timeout: 15 * 60_000,
  reporter: [['list']],
  use: { headless: true, viewport: { width: 1440, height: 900 } },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } } },
    { name: 'webkit', use: { ...devices['Desktop Safari'], viewport: { width: 1440, height: 900 } } },
  ],
})
