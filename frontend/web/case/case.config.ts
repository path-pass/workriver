// The product-path case (docs/design/next/product-path.md), and the same path with the team on a
// second machine: through the release build, `pnpm exec playwright test -c case/case.config.ts`, after
// `pnpm build` and
// `cargo build --release -p workriver --bin workriver --no-default-features` (WORKRIVER_PRODUCT
// names another file). Not a part of `pnpm e2e`; CI's e2e job runs it in the page tests' image, on
// the release build that crates/workriver/tests/product.sh has checked (.github/workflows/suite.yml).
import { defineConfig, devices } from '@playwright/test'

const page = { locale: 'en-US', viewport: { width: 1440, height: 900 } }

export default defineConfig({
  testDir: '.',
  testMatch: '*.case.ts',
  outputDir: '../../../.local/case-results',
  workers: 1,
  // The whole case; each step has its own (product-path.md 1, rule 7).
  timeout: 10 * 60_000,
  expect: { timeout: 0 },
  reporter: [['list', { printSteps: true }]],
  // As the page's tests: one more run in CI, named flaky when it passes (playwright.config.ts).
  retries: process.env.CI ? 1 : 0,
  use: { headless: true, trace: process.env.CI ? 'on-first-retry' : 'off', screenshot: 'only-on-failure' },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'], ...page } },
    { name: 'webkit', use: { ...devices['Desktop Safari'], ...page } },
  ],
})
