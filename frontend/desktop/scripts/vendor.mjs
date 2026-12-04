// Copies the terminal's libraries (client.md 4: @xterm/xterm 6 with its fit and WebGL add-ons,
// MIT) from node_modules into src/vendor/, which the client bundles; nothing is fetched at run
// time. Run after `pnpm install`; `tauri build` runs it first.
import { copyFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const from = join(root, 'node_modules', '@xterm')
const to = join(root, 'src', 'vendor')
mkdirSync(to, { recursive: true })
for (const [pkg, file, as] of [
  ['xterm', 'lib/xterm.mjs', 'xterm.mjs'],
  ['xterm', 'css/xterm.css', 'xterm.css'],
  ['xterm', 'LICENSE', 'LICENSE.xterm'],
  ['addon-fit', 'lib/addon-fit.mjs', 'addon-fit.mjs'],
  ['addon-webgl', 'lib/addon-webgl.mjs', 'addon-webgl.mjs'],
]) copyFileSync(join(from, pkg, file), join(to, as))
