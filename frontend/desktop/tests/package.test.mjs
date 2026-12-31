// What the packages say of themselves to macOS: the client is an application of the Dock, and only
// the test build is a background one, which the system never brings to the front as it starts.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

const read = name => readFileSync(new URL(`../src-tauri/${name}`, import.meta.url), 'utf8')

test('only the test build is a background application', () => {
  assert.doesNotMatch(read('Info.plist'), /<key>LSUIElement</)
  const { macOS } = JSON.parse(read('tauri.conf.json')).bundle
  assert.equal(macOS.infoPlist, undefined)
  assert.equal(JSON.parse(read('tauri.test.conf.json')).bundle.macOS.infoPlist, 'Info.test.plist')
  assert.match(read('Info.test.plist'), /<key>LSUIElement<\/key>\s*<true\/>/)
  const { scripts } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'))
  assert.doesNotMatch(scripts.app, /--config|test/)
  assert.match(scripts['app:test'], /--config src-tauri\/tauri\.test\.conf\.json/)
})
