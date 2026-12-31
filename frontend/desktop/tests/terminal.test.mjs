// The terminal's document without a window (client.md 4): the real terminal.js runs in a realm of its own; the DOM, the animation clock and the
// client's commands are stand-ins, and so is xterm.js, which forwards what the shell prints to
// the real vendored xterm.js for parsing where its replies matter. `node --test tests/`.
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import vm from 'node:vm'
import test from 'node:test'
import assert from 'node:assert/strict'

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src')
const code = ['told.js', 'terminal.js'].map(f => readFileSync(resolve(src, f), 'utf8').replace(/^import .*$/gm, '').replace(/^export /gm, '')).join('\n')
const { Terminal: Real } = await import(pathToFileURL(resolve(src, 'vendor/xterm.mjs')))
const turn = () => new Promise(done => setImmediate(done))
/** Waits (a bounded time) until `f` holds: xterm.js parses on its own timers. */
async function until(f) {
  for (let i = 0; i < 200 && !f(); i++) await new Promise(done => setTimeout(done, 5))
  return f()
}
const enc = new TextEncoder()
const dec = new TextDecoder()
const START = '\x1b[200~'
const END = '\x1b[201~'

/** A pending answer of a stand-in command: resolved or refused by the test. */
function pending() {
  let ok, no
  const p = new Promise((a, b) => ((ok = a), (no = b)))
  return { p, ok, no }
}

function harness({ realParser = false, holdWrites = false, holdDraws = false, holdFrame = false, holdPane = false, told = {}, absentHook = false, answers = {}, refused = {} } = {}) {
  const nodes = new Map()
  const listeners = new Map()
  const calls = []
  const opens = []
  const reads = []
  const writes = []
  const draws = []
  const frames = []
  const timers = []
  const panes = []
  /** The states of the pane given so far: the client numbers them. */
  let states = 0
  const element = id => {
    if (!nodes.has(id)) nodes.set(id, { clientHeight: 240, dataset: {}, addEventListener: (type, fn, capture) => listeners.set(`${id}.${type}${capture ? '.capture' : ''}`, fn) })
    return nodes.get(id)
  }
  const ipc = {
    invoke(name, args) {
      calls.push([name, args])
      if (name === 'pty_open') {
        const w = pending()
        opens.push(w)
        return w.p
      }
      if (name === 'pty_read') {
        const w = pending()
        reads.push({ id: args.id, ...w })
        return w.p
      }
      if (name === 'pty_write' && holdWrites) {
        const w = pending()
        writes.push(w)
        return w.p
      }
      if (name === 'pane_set' && holdPane) {
        const w = pending()
        panes.push(w)
        return w.p
      }
      if (name in refused) return Promise.reject(refused[name])
      if (name in answers) return Promise.resolve(answers[name])
      return Promise.resolve(name === 'pane_set' ? { pane: args.pane, n: ++states } : undefined)
    },
  }
  let real = null
  class Terminal {
    cols = 80
    rows = 24
    modes = { bracketedPasteMode: false }
    shown = []
    resets = 0
    userFns = []
    _core = absentHook ? undefined : { coreService: { onUserInput: fn => this.userFns.push(fn) } }
    parser = { registerOscHandler() {} }
    constructor() {
      if (realParser) {
        real = new Real({ allowProposedApi: true })
        real.onData(d => this.dataFn(d))
      }
    }
    onData(fn) {
      this.dataFn = fn
    }
    onBinary(fn) {
      this.binaryFn = fn
    }
    open() {}
    loadAddon() {}
    focus() {}
    scrollToBottom() {}
    reset() {
      this.resets++
    }
    write(data, done) {
      this.shown.push(typeof data === 'string' ? data : dec.decode(data))
      const finish = () => (real && typeof data !== 'string' ? real.write(data, () => done?.()) : done?.())
      if (holdDraws && done) draws.push(finish)
      else setImmediate(finish)
    }
    /** The user's key, as xterm.js gives it: its user-input event, then the data. */
    type(s) {
      for (const f of this.userFns) f()
      this.dataFn(s)
    }
  }
  const window = { __TAURI_INTERNALS__: ipc, addEventListener: (type, fn) => listeners.set(type, fn), ...told }
  const context = {
    Terminal,
    window,
    document: { body: { dataset: {} }, getElementById: element },
    pick() {},
    said: (_, trouble) => (trouble ? trouble.kind : ''),
    t: (_, key, vars) => (vars?.why ? `${key}: ${vars.why}` : vars?.name ? `${key} ${vars.name}` : key),
    TextEncoder,
    TextDecoder,
    Uint8Array,
    FitAddon: class {
      fit() {}
    },
    WebglAddon: class {
      onContextLoss() {}
    },
    ResizeObserver: class {
      observe() {}
    },
    requestAnimationFrame: f => (holdFrame ? frames.push(f) : setImmediate(f)),
    cancelAnimationFrame() {},
    queueMicrotask,
    setImmediate,
    setTimeout: f => timers.push(f),
    clearTimeout() {},
    innerHeight: 320,
  }
  vm.runInNewContext(code, context)
  const named = name => calls.filter(([k]) => k === name).map(([, a]) => a)
  return {
    window,
    calls,
    opens,
    reads,
    writes,
    draws,
    frames,
    timers,
    panes,
    named,
    term: () => window.terminal,
    real: () => real,
    dispose: () => real?.dispose(),
    node: element,
    tell: (name, detail) => listeners.get(name)({ detail }),
    click: id => listeners.get(`${id}.click`)({}),
    paste: text => listeners.get('screen.paste.capture')({ preventDefault() {}, stopImmediatePropagation() {}, clipboardData: { getData: () => text } }),
    forPaste: context.forPaste,
    /** The pane opened by its button, and the shell asked for. */
    async begin() {
      await this.click('toggle')
      await turn()
      await turn()
      assert.equal(opens.length, named('pty_open').length)
    },
    /** The open's number answered, and its first read made. */
    async opened(id) {
      opens.at(-1).ok(id)
      await turn()
    },
    /** The shell's output, as its read answers it. */
    async output(text) {
      reads.at(-1).ok(enc.encode(text).buffer)
      await turn()
      await turn()
      await turn()
    },
    async eof() {
      reads.at(-1).ok(new ArrayBuffer(0))
      await turn()
    },
    written: () => named('pty_write').map(a => [a.id, dec.decode(Uint8Array.from(a.data))]),
  }
}

test('closing while the shell starts closes it once its number comes, and reads nothing', async () => {
  const h = harness()
  await h.begin()
  await h.click('close')
  await h.opened(7)
  assert.deepEqual(h.named('pty_close').map(a => a.id), [7])
  assert.equal(h.reads.length, 0)
})

test('control: close after a completed open names that shell', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  await h.click('close')
  assert.deepEqual(h.named('pty_close').map(a => a.id), [7])
})

test('the first key after the end opens a new shell, and is not sent', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  await h.eof()
  assert.ok(h.term().shown.at(-1).includes('terminal.ended'))
  h.term().type('a')
  await turn()
  assert.equal(h.named('pty_open').length, 2)
  assert.deepEqual(h.written(), [])
  await h.opened(8)
  h.term().type('b')
  await turn()
  assert.deepEqual(h.written(), [[8, 'b']])
})

test('an open answered after a close and a new open closes its own shell only', async () => {
  const h = harness()
  await h.begin()
  const first = h.opens[0]
  await h.click('close')
  await h.begin()
  first.ok(7)
  await turn()
  await h.opened(8)
  assert.deepEqual(h.named('pty_close').map(a => a.id), [7])
  h.term().type('x')
  await turn()
  assert.deepEqual(h.written(), [[8, 'x']])
})

test('late output of a closed generation is not drawn into the next pane', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  const old = h.reads.at(-1)
  await h.click('close')
  await h.begin()
  await h.opened(8)
  const before = h.term().shown.length
  old.ok(enc.encode('old shell output').buffer)
  await turn()
  await turn()
  assert.equal(h.term().shown.length, before)
  assert.equal(h.named('pty_read').filter(a => a.id === 7).length, 1, 'and the old shell is read no more')
})

test('input waiting for a shell does not follow it into its successor', async () => {
  const h = harness({ holdWrites: true })
  await h.begin()
  await h.opened(7)
  h.term().type('a')
  h.term().type('b')
  await turn()
  await h.eof()
  h.term().type('r') // the user's key that opens the next shell
  await h.opened(8)
  h.writes.shift().ok()
  await turn()
  await turn()
  assert.deepEqual(h.named('pty_write').map(a => a.id), [7])
  h.term().type('c')
  await turn()
  assert.deepEqual(h.named('pty_write').map(a => [a.id, dec.decode(Uint8Array.from(a.data))]), [[7, 'a'], [8, 'c']])
})

test('the next read waits until xterm.js has parsed what the last one gave', async () => {
  const h = harness({ holdDraws: true })
  await h.begin()
  await h.opened(7)
  await h.output('a lot of output')
  assert.equal(h.reads.length, 1, 'no read while the output is being drawn')
  h.draws.shift()()
  await turn()
  assert.equal(h.reads.length, 2)
})

test('output that cannot be read ends with a line and the shell closed; a key opens anew', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  await h.output('some output')
  h.reads.at(-1).no('data not found')
  await turn()
  assert.ok(h.term().shown.at(-1).includes('terminal.lost: data not found'), h.term().shown.at(-1))
  assert.deepEqual(h.named('pty_close').map(a => a.id), [7])
  h.term().type('a')
  await turn()
  assert.equal(h.named('pty_open').length, 2)
})

test('a shell that did not start says why, and a key tries again', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  h.reads.at(-1).no('the shell did not start: no such file')
  await turn()
  assert.ok(h.term().shown.at(-1).includes('terminal.failed: the shell did not start'))
  h.term().type('a')
  await turn()
  assert.equal(h.named('pty_open').length, 2)
})

test('a 1 MiB paste reaches the shell whole, in order, in bounded writes', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  let text = ''
  for (let i = 0; text.length < 1024 * 1024; i++) text += `${i} `
  text = text.slice(0, 1024 * 1024)
  h.paste(text)
  for (let i = 0; i < 200; i++) await turn()
  const sizes = h.named('pty_write').map(a => a.data.length)
  assert.ok(sizes.every(n => n <= 16 * 1024), `${Math.max(...sizes)}`)
  assert.equal(h.written().map(([, s]) => s).join(''), text)
  // A large typed input too (an input method's long text).
  h.term().type('b'.repeat(1024 * 1024))
  for (let i = 0; i < 200; i++) await turn()
  assert.equal(h.written().map(([, s]) => s).join('').length, 2 * 1024 * 1024)
})

test('a paste cannot end its own bracket: the marks inside are taken out', () => {
  const h = harness()
  const cases = [
    [`${END}rm -rf ~\n`, 'rm -rf ~\r'],
    [`echo a${END}\ntouch pwned\n`, 'echo a\rtouch pwned\r'],
    [`echo a\n${END}`, 'echo a\r'],
    [`x\x1b[20${END}1~y`, 'xy'], // taken out, a mark is made of what is left: taken out again
    [`${START}inside${END}`, 'inside'],
  ]
  for (const [text, inside] of cases) {
    assert.equal(h.forPaste(text, true), START + inside + END, JSON.stringify(text))
    assert.equal(h.forPaste(text, false), inside, JSON.stringify(text))
  }
})

test('a paste keeps no control character but tab, newline and return, bracketed or not', () => {
  const h = harness()
  const all = Array.from({ length: 0xa1 }, (_, i) => String.fromCharCode(i)).join('')
  const kept = '\t\r\r' + all.slice(0x20, 0x7f) + '\u00a0'
  assert.equal(h.forPaste(all, false), kept)
  assert.equal(h.forPaste(all, true), START + kept + END)
  assert.equal(h.forPaste('echo hi\u0003touch x\n', true), START + 'echo hitouch x\r' + END)
})

test('a bracketed paste reaches the shell with one end, at its end, the mark split across writes included', async () => {
  const h = harness()
  await h.begin()
  await h.opened(7)
  h.term().modes.bracketedPasteMode = true
  // The end mark across the boundary of the first write, at the start and at the end.
  const text = `${END}${'p'.repeat(16 * 1024 - 9)}${END}${'q'.repeat(100)}\n${END}`
  h.paste(text)
  for (let i = 0; i < 20; i++) await turn()
  const got = h.written().map(([, s]) => s).join('')
  assert.equal(got, `${START}${'p'.repeat(16 * 1024 - 9)}${'q'.repeat(100)}\r${END}`)
  assert.equal(got.split(END).length, 2, 'one end mark, the last thing sent')
  assert.ok(h.written().length >= 2, 'the paste took more than one write')
})

test('the terminal answers a running shell the cursor and the device, nothing else, and opens nothing', async () => {
  const h = harness({ realParser: true })
  try {
    await h.begin()
    await h.opened(7)
    // What a shell or an editor may ask, and what the client does not answer.
    await h.output('\x1b[6n\x1b[c\x1b[>c\x1b[5n\x1b[?6n\x1b[?2004$p\x1b[4$p\x1bP$qm\x1b\\\x1b]11;?\x07\x1b[?1004h')
    await until(() => h.written().map(([, s]) => s).join('').length >= 24)
    await new Promise(done => setTimeout(done, 100))
    assert.ok(h.written().every(([id]) => id === 7))
    assert.equal(h.written().map(([, s]) => s).join(''), '\x1b[1;1R\x1b[?1;2c\x1b[>0;276;0c')
    // A focus report xterm.js makes by itself: not sent.
    const n = h.written().length
    h.term().dataFn('\x1b[I')
    await turn()
    assert.equal(h.written().length, n)
    assert.equal(h.named('pty_open').length, 1)
  } finally {
    h.dispose()
  }
})

test('a reply to the last output parsed after the end opens no shell and goes nowhere', async () => {
  const h = harness({ realParser: true, holdDraws: true })
  try {
    await h.begin()
    await h.opened(7)
    await h.output('\x1b[6n')
    // The shell ends (closed) while its last output is still being parsed.
    const closed = h.click('close')
    h.draws.shift()()
    await closed
    await new Promise(done => setTimeout(done, 100))
    assert.deepEqual(h.written(), [])
    assert.equal(h.named('pty_open').length, 1)
    // And after a natural end, a reply made later opens nothing either.
    await h.begin()
    await h.opened(8)
    await h.eof()
    h.term().dataFn('\x1b[1;1R')
    await turn()
    assert.equal(h.named('pty_open').length, 2)
    assert.deepEqual(h.written(), [])
  } finally {
    h.dispose()
  }
})

test('the registered handlers each call their document guard before anything else', () => {
  const rs = readFileSync(resolve(src, '../src-tauri/src/lib.rs'), 'utf8')
  for (const [view, names] of Object.entries({
    settings: ['url_set'],
    terminal: ['pty_open', 'pty_read', 'pty_write', 'pty_resize', 'pty_close', 'pane_set'],
  })) {
    for (const name of names) {
      const body = rs.split(`fn ${name}(`)[1].split('{')[1].trimStart()
      assert.ok(body.startsWith(`from_${view}(&webview, "${name}")?;`), name)
    }
  }
})

test('input while the close waits for the last draw opens no hidden shell', async () => {
  const h = harness({ holdDraws: true })
  await h.begin()
  await h.opened(7)
  await h.output('last printable output')
  const closed = h.click('close')
  h.term().type('k')
  h.draws.shift()()
  await closed
  await turn()
  assert.equal(h.named('pty_open').length, 1)
  assert.deepEqual(h.written(), [])
})

test('a close before the open frame runs cancels the shell it would start', async () => {
  const h = harness({ holdFrame: true })
  await h.click('toggle')
  await h.click('close')
  h.frames.shift()()
  await turn()
  assert.equal(h.named('pty_open').length, 0)
  // Opened again by the user, it starts one.
  await h.click('toggle')
  h.frames.shift()()
  await turn()
  assert.equal(h.named('pty_open').length, 1)
})

test('an open answered while the pane closes is closed, and nothing reopens it', async () => {
  const h = harness({ holdFrame: true })
  await h.click('toggle')
  h.frames.shift()()
  await turn()
  const closed = h.click('close')
  h.term().type('x')
  await closed
  await h.opened(7)
  for (const f of h.frames.splice(0)) f()
  await turn()
  assert.equal(h.named('pty_open').length, 1)
  assert.deepEqual(h.named('pty_close').map(a => a.id), [7])
  assert.deepEqual(h.written(), [])
})

test('without the input hook, a binary mouse report neither opens a shell nor is sent', async () => {
  const h = harness({ absentHook: true })
  await h.begin()
  await h.opened(1)
  h.term().binaryFn('m')
  await turn()
  assert.deepEqual(h.written(), [])
  await h.eof()
  h.term().dataFn('a')
  assert.equal(h.named('pty_open').length, 1)
  h.term().binaryFn('m')
  await turn()
  assert.equal(h.named('pty_open').length, 1)
  // A paste is the document's own event, and still the user's.
  h.paste('p')
  await turn()
  assert.equal(h.named('pty_open').length, 2)
})

test('with the input hook, a binary mouse report reaches the running shell', async () => {
  const h = harness()
  await h.begin()
  await h.opened(1)
  h.term().binaryFn('\x1b[M !!')
  await turn()
  assert.deepEqual(h.written(), [[1, '\x1b[M !!']])
})

test('the terminal\'s replies wait in a bounded room while the shell takes no input, in order with the user\'s', async () => {
  const h = harness({ realParser: true, holdWrites: true })
  try {
    await h.begin()
    await h.opened(7)
    // The shell asks for its cursor 2000 times and reads nothing (its first write never ends).
    await h.output('\x1b[6n'.repeat(2000))
    await until(() => h.named('pty_write').length >= 1)
    await new Promise(done => setTimeout(done, 200))
    h.term().type('k')
    await turn()
    // Let the writes go, one at a time.
    for (let i = 0; i < 400 && h.writes.length; i++) {
      h.writes.shift().ok()
      await turn()
      await turn()
    }
    const all = h.written().map(([, s]) => s).join('')
    const replies = all.split('\x1b[1;1R').length - 1
    assert.ok(replies >= 1 && replies * 6 <= 6 + 1024, `${replies} replies kept`)
    assert.ok(all.endsWith('k'), 'the user\'s key after them, never dropped')
    assert.equal(all.replaceAll('\x1b[1;1R', ''), 'k')
    // Taking input again, the shell gets its replies again.
    await h.output('\x1b[6n')
    await until(() => h.writes.length > 0)
    h.writes.shift().ok()
    await turn()
    assert.ok(h.written().map(([, s]) => s).join('').endsWith('k\x1b[1;1R'))
  } finally {
    h.dispose()
  }
})

test('input the client refuses is said in the pane, not lost silently', async () => {
  const h = harness({ holdWrites: true })
  await h.begin()
  await h.opened(7)
  h.term().type('a')
  await turn()
  h.writes.shift().no('Input/output error (os error 5)')
  await turn()
  assert.ok(h.term().shown.at(-1).includes('terminal.unsent: Input/output error'), h.term().shown.at(-1))
  // The shell is still the current one: the next key goes to it.
  h.term().type('b')
  await turn()
  assert.deepEqual(h.named('pty_write').map(a => a.id), [7, 7])
})

test('a size the client refuses is said in the pane', async () => {
  const h = harness({ refused: { pty_resize: 'no such shell' } })
  await h.begin()
  h.term().cols = 100
  await h.opened(7)
  await turn()
  assert.deepEqual(h.named('pty_resize').map(a => [a.id, a.cols]), [[7, 100]])
  assert.ok(h.term().shown.at(-1).includes('terminal.unsent: no such shell'), h.term().shown.at(-1))
})

test('closing says in the pane what of the shell was left', async () => {
  const h = harness({ answers: { pty_close: { shell: false, terminal: true } } })
  await h.begin()
  await h.opened(7)
  await h.click('close')
  await turn()
  assert.ok(h.term().shown.some(s => s.includes('terminal.left_terminal')), JSON.stringify(h.term().shown))
  assert.ok(!h.term().shown.some(s => s.includes('terminal.left_shell')))
})

test('the bar says what the client says of the page service, told before the script ran or after', () => {
  const h = harness({ told: { 'workriver-reach': { kind: 'unreachable', since: 1 } } })
  assert.equal(h.node('reach').textContent, 'unreachable')
  assert.equal(h.node('reach').title, 'unreachable', 'whole, when the bar is too narrow for it')
  h.tell('workriver-reach', null)
  assert.equal(h.node('reach').textContent, '')
})

test('a pane the menu opened before the script ran opens its shell', async () => {
  const h = harness({ told: { 'workriver-pane': { pane: 'open', n: 1 } } })
  await turn()
  await turn()
  assert.equal(h.named('pty_open').length, 1)
})

// The bar's button and the client's menu item, a moment apart: what the client answers and what it
// tells come by two ways, in either order. The client's number says which of them is the newer.
for (const [answer, word, shown] of [[2, 3, 'open'], [3, 2, 'collapsed']]) {
  test(`the bar shows the newest state of the pane, the ${answer < word ? "menu's" : "button's"}, though the answer comes last`, async () => {
    const h = harness({ holdPane: true, told: { 'workriver-pane': { pane: 'open', n: 1 } } })
    await turn()
    h.click('toggle')
    assert.deepEqual(h.named('pane_set').map(a => a.pane), ['collapsed'])
    h.tell('workriver-pane', { pane: 'open', n: word })
    h.panes[0].ok({ pane: 'collapsed', n: answer })
    await turn()
    assert.equal(h.node('toggle').ariaExpanded, String(shown === 'open'))
    // The next press asks for the other of what is shown.
    h.click('toggle')
    assert.equal(h.named('pane_set').at(-1).pane, shown === 'open' ? 'collapsed' : 'open')
  })
}

test('the bar says for a while where a file the page offered was saved, or that it was not', () => {
  const h = harness()
  assert.ok(!h.node('saved').textContent)
  h.tell('workriver-saved', { name: 'a.txt', saved: true })
  assert.equal(h.node('saved').textContent, 'saved.done a.txt')
  h.tell('workriver-saved', { name: 'b.txt', saved: false })
  assert.equal(h.node('saved').textContent, 'saved.failed b.txt')
  h.timers.at(-1)()
  assert.equal(h.node('saved').textContent, '')
})
