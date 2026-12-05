// The react-virtuoso patch (patches/README.md) against the unpatched build, in real browsers: on
// every path the patch is not for (a first mount with both size props, an index that goes down
// with nothing to move) the patched library does what the unpatched one does; on the prepend
// the patched one holds the view and the unpatched one does not.
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import react from '@vitejs/plugin-react'
import { build } from 'vite'
import { TEMP } from './daemon'

const WEB = resolve(import.meta.dirname, '..')
const FIXTURE = join(import.meta.dirname, '__fixtures__', 'virtuoso')
const PATCH = join(WEB, 'patches', 'react-virtuoso@4.18.24.patch')

let dir = ''
const bundles = { patched: '', unpatched: '' }

test.beforeAll(async () => {
  mkdirSync(TEMP, { recursive: true })
  dir = mkdtempSync(join(TEMP, 'virtuoso-'))
  // The unpatched library: the installed one with the patch taken back.
  const unpatched = join(dir, 'unpatched')
  mkdirSync(join(unpatched, 'dist'), { recursive: true })
  copyFileSync(join(WEB, 'node_modules', 'react-virtuoso', 'dist', 'index.mjs'), join(unpatched, 'dist', 'index.mjs'))
  execFileSync('patch', ['-R', '-p1', '-s', '-d', unpatched, '-i', PATCH])
  for (const which of ['patched', 'unpatched'] as const) {
    const out = join(dir, which, 'out')
    await build({
      configFile: false,
      logLevel: 'silent',
      root: FIXTURE,
      plugins: [react()],
      define: { 'process.env.NODE_ENV': '"production"' },
      resolve: {
        alias: which === 'unpatched' ? [{ find: /^react-virtuoso$/, replacement: join(unpatched, 'dist', 'index.mjs') }] : [],
        dedupe: ['react', 'react-dom'],
      },
      build: { outDir: out, emptyOutDir: true, minify: false, lib: { entry: join(FIXTURE, 'main.tsx'), formats: ['iife'], name: 'fixture', fileName: () => 'fixture.js' } },
    })
    bundles[which] = readFileSync(join(out, 'fixture.js'), 'utf8')
  }
})
test.afterAll(() => rmSync(dir, { recursive: true, force: true }))

async function run(page: Page, which: keyof typeof bundles, scenario: string) {
  await page.setContent('<!doctype html><html><body style="margin:0"></body></html>')
  await page.addScriptTag({ content: bundles[which] })
  return page.evaluate(s => (window as unknown as { scenarios: Record<string, () => Promise<unknown>> }).scenarios[s]!(), scenario)
}

for (const scenario of ['firstMount', 'hiddenDecrease']) {
  test(`${scenario}_is_as_unpatched`, async ({ page }) => {
    const unpatched = await run(page, 'unpatched', scenario)
    expect(await run(page, 'patched', scenario)).toEqual(unpatched)
  })
}

test('a_prepend_holds_the_view_only_with_the_patch', async ({ page }) => {
  expect(await run(page, 'patched', 'prepend')).toEqual({ moved: 0 })
  expect(((await run(page, 'unpatched', 'prepend')) as { moved: number }).moved).toBeGreaterThan(1)
})
