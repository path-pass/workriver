/// <reference types="vitest/config" />
import { randomUUID } from 'node:crypto'
import path from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite'

// Mermaid registers its ELK layout (1.5 MB) as a chunk it loads by name; the frame never asks
// for it (layout 'dagre', which a block cannot change: src/content/diagram/config.ts), so the
// build puts an empty module in its place. Were it asked for anyway, that diagram fails to
// draw and shows its code.
const noElk = (): Plugin => ({
  name: 'mermaid-without-elk',
  enforce: 'pre',
  resolveId: (source, importer) =>
    importer?.includes('/mermaid/dist/') && /^\.\/elk-\w+\.mjs$/.test(source) ? '\0mermaid-without-elk' : undefined,
  load: id => (id === '\0mermaid-without-elk' ? 'export {}' : undefined),
})

// One id per build (docs/design/next/wire.md 3): compiled into the page as `__WORKRIVER_BUILD__`
// and written beside it as `build.txt`, which the service embeds and names on every answer; a
// page of another build loads the document again. Under `vite serve` (and vitest) the page is
// no build: its id is `dev`, which is never compared.
const buildId = (command: string) => (command === 'build' ? randomUUID().replaceAll('-', '') : 'dev')

const buildTxt = (id: string): Plugin => ({
  name: 'workriver-build-id',
  apply: 'build',
  generateBundle() {
    this.emitFile({ type: 'asset', fileName: 'build.txt', source: `${id}\n` })
  },
})

export default defineConfig(({ command }) => {
  const build = buildId(command)
  // Like the browser suite, guard against a hung test or hook. This is no performance target.
  const hangTimeout = 60_000
  return {
    define: { __WORKRIVER_BUILD__: JSON.stringify(build) },
    plugins: [react(), tailwindcss(), buildTxt(build)],
    resolve: { alias: { '@': path.resolve(import.meta.dirname, './src') } },
    // The service's API, from `workriver serve`. It answers only its own Host and Origin.
    server: {
      proxy: {
        '/api': { target: 'http://127.0.0.1:47820', changeOrigin: true, headers: { origin: 'http://127.0.0.1:47820' } },
      },
    },
    // Two entries until the cutover (docs/design/next/page.md 21.4): the old page for the old
    // binary, and `next.html`, which the next model's service serves at `/`.
    build: { rollupOptions: { input: { index: path.resolve(import.meta.dirname, 'index.html'), next: path.resolve(import.meta.dirname, 'next.html') } } },
    // The script of the frame mermaid draws in (src/content/diagram/draw.ts) is built on its own,
    // as a worker's is; as modules, so each kind of diagram stays a chunk loaded when needed.
    worker: { format: 'es', plugins: () => [noElk()] },
    // `pnpm test`: the page's logic and its safety-relevant views, in a DOM of happy-dom.
    test: {
      environment: 'happy-dom',
      include: ['src/**/*.test.{ts,tsx}'],
      testTimeout: hangTimeout,
      hookTimeout: hangTimeout,
    },
  }
})
