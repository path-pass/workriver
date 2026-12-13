// @vitest-environment node
import { createHash } from 'node:crypto'
import { relative, resolve } from 'node:path'
import { build, type Plugin } from 'vite'
import { expect, it } from 'vitest'

/** Build the real next entry, including each worker's separate build. */
async function pageBuild(mock: string) {
  const modules = new Set<string>()
  const capture = (): Plugin => ({
    name: 'next-page-modules',
    generateBundle() {
      for (const id of this.getModuleIds()) {
        const path = relative(resolve('src'), id.split('?')[0]!)
        if (!path.startsWith('..')) modules.add(path)
      }
    },
  })
  const result = await build({
    envDir: false,
    logLevel: 'silent',
    // One build id for both builds: each build names its own (wire.md 3), which is not what is compared.
    define: { 'import.meta.env.VITE_MOCK': JSON.stringify(mock), __WORKRIVER_BUILD__: JSON.stringify('graph-test') },
    plugins: [
      capture(),
      {
        name: 'capture-next-workers',
        config(config) {
          const existing = config.worker?.plugins
          config.worker = { ...config.worker, plugins: () => [...(existing?.() ?? []), capture()] }
        },
      },
    ],
    build: { write: false, rollupOptions: { input: resolve('next.html') } },
  })
  const files = new Map<string, string>()
  for (const output of Array.isArray(result) ? result : [result]) {
    if (!('output' in output)) throw new Error('Expected a completed build')
    for (const f of output.output) {
      if (f.fileName === 'build.txt') continue
      files.set(f.fileName, createHash('sha256').update(f.type === 'chunk' ? f.code : f.source).digest('hex'))
    }
  }
  return { modules, files }
}

/** What the new page may reach outside src/next/: what both pages share (page.md 21.4). */
const SHARED = [
  /^i18n\//,
  /^ui\//,
  /^lib\//,
  /^session\//,
  /^content\//,
  /^attachments\//,
  /^theme\.ts$/,
  /^index\.css$/,
  /^agents\/Mark\.tsx$/,
  /^attention\/(sound|notice)\.ts$/,
  /^machines\/format\.tsx$/,
  /^api\/http\.ts$/,
]

it('next.html and its workers only reach shared or next modules, with identical output in mock mode', async () => {
  const normal = await pageBuild('')
  const mock = await pageBuild('1')
  for (const { modules } of [normal, mock]) {
    for (const path of ['next/main.tsx', 'next/intents/layout.worker.ts', 'i18n/next/projects/ja.ts']) {
      expect(modules).toContain(path)
    }
    expect([...modules].filter(f => !f.startsWith('next/') && !SHARED.some(r => r.test(f)))).toEqual([])
  }
  expect(mock.files).toEqual(normal.files)
}, 120_000)
