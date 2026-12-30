// The bundled documents without a window (client.md 2): their dictionaries, and the settings'
// document, its real settings.js run in a realm of its own with a stand-in DOM and command.
import { readdirSync, readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import vm from 'node:vm'
import test from 'node:test'
import assert from 'node:assert/strict'
import { dictionaries, pick, said, t } from '../src/i18n.js'

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src')
const read = name => readFileSync(resolve(src, name), 'utf8')
const bare = name => read(name).replace(/^import .*$/gm, '').replace(/^export /gm, '')
const turn = () => new Promise(done => setImmediate(done))
const en = pick(['en'])

test('the three languages are in step', () => {
  const [first, ...others] = Object.values(dictionaries).map(d => Object.keys(d).sort())
  assert.ok(first.length > 0)
  for (const k of others) assert.deepEqual(k, first)
})

test('every key a document names is there, and every key there is named', () => {
  const texts = readdirSync(src).filter(f => f.endsWith('.js')).map(read).join('\n')
  const named = new Set([...texts.matchAll(/'((?:terminal|settings|reach|saved)\.[a-z_]+)'/g)].map(m => m[1]))
  assert.deepEqual([...named].sort(), Object.keys(en).sort())
})

test('no name of a button ends in dots', () => {
  for (const l of ['en', 'ja', 'zh-CN']) for (const [k, v] of Object.entries(pick([l]))) assert.ok(!/(…|\.\.\.)$/.test(v), `${l} ${k}: ${v}`)
})

test('a name in a sentence is shown as it is', () => {
  for (const name of ["$&$'x.txt", '$$.txt', '{name}.txt']) assert.equal(t({ k: 'Saved {name}.' }, 'k', { name }), `Saved ${name}.`)
})

test('the sentence says since when the page service last answered', () => {
  const now = new Date()
  const at = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 14, 2)
  const say = (trouble, l = 'en') => said(pick([l]), trouble, [l])
  assert.equal(say({ kind: 'unreachable', since: +at }), 'Cannot reach the page service since 14:02; if the authentication expired, authenticate again')
  assert.match(say({ kind: 'unreachable', since: +at }, 'zh-CN'), /14:02/)
  assert.match(say({ kind: 'unreachable', since: +at }, 'ja'), /14:02/)
  // On another day, the day too: "14:02" alone would be today's.
  const before = new Date(at)
  before.setDate(at.getDate() - 1)
  assert.match(say({ kind: 'unreachable', since: +before }), new RegExp(`since ${before.getMonth() + 1}/${before.getDate()}, 14:02;`))
  assert.equal(say({ kind: 'unreachable', since: null }), t(en, 'reach.never'))
  assert.equal(say({ kind: 'not_loaded' }), t(en, 'reach.not_loaded'))
  assert.equal(say(null), '')
})

/** The settings' document, with `early` as what the client told it before its script ran. */
function settings({ early, refuse } = {}) {
  const nodes = {}
  const calls = []
  const listeners = {}
  const node = id => (nodes[id] ??= { id, value: '', textContent: '', hidden: id === 'back', wrong: false, on: {}, classList: { toggle: (_, on) => (node(id).wrong = on) }, addEventListener: (type, f) => (node(id).on[type] = f), focus() {} })
  const window = {
    __TAURI_INTERNALS__: { invoke: (name, args) => (calls.push([name, { ...args }]), refuse ? Promise.reject(refuse) : Promise.resolve()) },
    addEventListener: (type, f) => (listeners[type] = f),
  }
  if (early) window['workriver-settings'] = early
  vm.runInNewContext(bare('told.js') + bare('settings.js'), { window, document: { getElementById: node }, pick: () => en, said, t })
  return {
    nodes,
    calls,
    tell: detail => listeners['workriver-settings']({ detail }),
    submit: () => nodes.form.on.submit({ preventDefault() {} }),
  }
}

const URL_SET = 'http://127.0.0.1:1/'

test('the settings show what the client told them, before their script ran or after', () => {
  const state = { url: URL_SET, page: false, said: { kind: 'unreachable', since: null } }
  const late = settings()
  late.tell(state)
  for (const d of [late, settings({ early: state })]) {
    assert.equal(d.nodes.url.value, URL_SET)
    assert.equal(d.nodes.said.textContent, t(en, 'reach.never'))
    assert.ok(d.nodes.said.wrong && d.nodes.back.hidden)
  }
})

test('an address being opened is said so, and nothing is said over a page', () => {
  const d = settings({ early: { url: null, page: false, said: null } })
  assert.equal(d.nodes.said.textContent, '')
  d.tell({ url: URL_SET, page: false, said: null })
  assert.equal(d.nodes.said.textContent, t(en, 'settings.opening'))
  assert.ok(!d.nodes.said.wrong)
  d.tell({ url: URL_SET, page: true, said: null })
  assert.equal(d.nodes.said.textContent, '')
  assert.ok(!d.nodes.back.hidden)
})

test('what the user types stays when the client tells the same address again', () => {
  const d = settings({ early: { url: URL_SET, page: false, said: null } })
  d.nodes.url.value = 'http://typed'
  d.tell({ url: URL_SET, page: false, said: { kind: 'not_loaded' } })
  assert.equal(d.nodes.url.value, 'http://typed')
})

test('the address typed is set by the one command, and the way back sets none', () => {
  const d = settings({ early: { url: URL_SET, page: true, said: null } })
  d.nodes.url.value = 'https://other.example'
  d.submit()
  d.nodes.back.on.click()
  assert.deepEqual(d.calls, [['url_set', { url: 'https://other.example' }], ['url_set', { url: null }]])
})

test('an address refused, or not kept, is said', async () => {
  for (const [refuse, text] of [['address', t(en, 'settings.address')], ['disk full', t(en, 'settings.not_kept', { why: 'disk full' })]]) {
    const d = settings({ refuse })
    d.submit()
    await turn()
    assert.equal(d.nodes.said.textContent, text)
    assert.ok(d.nodes.said.wrong)
  }
})
