// The terminal's pane (client.md 2 and 4, decisions 139 and 146): its bar, the button that opens
// and collapses it, the handle dragged for its height, and xterm.js on the client's own pty.
// This document is the only one that reaches the pty's four commands and the pane's one; it
// starts no program of its own and reads nothing the shell prints but to draw it.
import { Terminal } from './vendor/xterm.mjs'
import { FitAddon } from './vendor/addon-fit.mjs'
import { WebglAddon } from './vendor/addon-webgl.mjs'
import { pick, t } from './i18n.js'

const dict = pick()
const I = window.__TAURI_INTERNALS__
const $ = id => document.getElementById(id)
const [handle, toggle, max, close, screen] = ['handle', 'toggle', 'max', 'close', 'screen'].map($)

$('name').textContent = t(dict, 'terminal.bar')
handle.title = t(dict, 'terminal.resize')
close.title = close.ariaLabel = t(dict, 'terminal.close')

/** The pane as the client last set it: `collapsed`, `open` or `max`. */
let pane = 'collapsed'
/** The shell's number while one runs; `ended` once one ended and no other was opened. */
let shell = null
let ended = false
let opening = false
let term = null
let fit = null

function render() {
  const collapsed = pane === 'collapsed'
  document.body.dataset.pane = pane
  toggle.title = toggle.ariaLabel = t(dict, collapsed ? 'terminal.open' : 'terminal.collapse')
  toggle.ariaExpanded = String(!collapsed)
  max.hidden = close.hidden = collapsed
  max.textContent = pane === 'max' ? '⤡' : '⤢'
  max.title = max.ariaLabel = t(dict, pane === 'max' ? 'terminal.restore' : 'terminal.maximize')
}

/** The pane's one command; the client clamps the height to the window and moves both views. */
async function setPane(kind, height) {
  apply(await I.invoke('pane_set', height === undefined ? { pane: kind } : { pane: kind, height }))
}

function apply(state) {
  pane = state.pane
  render()
  if (pane !== 'collapsed') {
    make()
    requestAnimationFrame(() => {
      refit()
      if (shell === null && !ended) open()
      term.focus()
    })
  }
}

/** xterm.js, made the first time the pane opens. What the shell prints changes nothing outside
 * the pane (client.md 4, check 7): no clipboard, no link, no title. */
function make() {
  if (term) return
  term = new Terminal({
    cursorBlink: false,
    fontFamily: 'Menlo, ui-monospace, monospace',
    fontSize: 12,
    scrollback: 5000,
    allowProposedApi: false,
    // OSC 8 is swallowed below; should one ever reach a link, activating it does nothing.
    linkHandler: { activate() {} },
    theme: { background: '#1e1e1e', foreground: '#dddddd' },
  })
  // OSC 52 (the clipboard): handled by nothing, and the clipboard add-on is not loaded.
  // OSC 8 (hyperlinks): taken as text. OSC 0, 1, 2 (titles): not shown anywhere.
  for (const osc of [52, 8, 0, 1, 2]) term.parser.registerOscHandler(osc, () => true)
  fit = new FitAddon()
  term.loadAddon(fit)
  term.open(screen)
  try {
    const gl = new WebglAddon()
    gl.onContextLoss(() => gl.dispose())
    term.loadAddon(gl)
  } catch {
    // The DOM renderer draws it then.
  }
  term.onData(data => keys(new TextEncoder().encode(data)))
  term.onBinary(data => keys(Uint8Array.from(data, c => c.charCodeAt(0) & 255)))
  new ResizeObserver(refit).observe(screen)
  // For the client's tests: what the terminal shows.
  window.terminal = term
}

function refit() {
  if (!term || pane === 'collapsed' || screen.clientHeight === 0) return
  const before = [term.cols, term.rows]
  fit.fit()
  if (shell !== null && (term.cols !== before[0] || term.rows !== before[1])) {
    I.invoke('pty_resize', { id: shell, cols: term.cols, rows: term.rows }).catch(() => {})
  }
}

/** A channel for the shell's output: its messages may come out of order, and are written in
 * the order the client sent them; its end is the shell's. */
function channel(number) {
  const waiting = new Map()
  let next = 0
  let last = null
  const id = I.transformCallback(m => {
    if ('end' in m) last = m.index
    else waiting.set(m.index, m.message)
    while (waiting.has(next)) {
      term.write(new Uint8Array(waiting.get(next)))
      waiting.delete(next++)
    }
    if (last !== null && next >= last) {
      I.unregisterCallback(id)
      endedShell(number)
    }
  })
  return { id, number }
}

let numbers = 0
let current = null

async function open() {
  if (opening) return
  opening = true
  ended = false
  const c = channel(++numbers)
  current = c.number
  try {
    shell = await I.invoke('pty_open', { output: `__CHANNEL__:${c.id}`, cols: term.cols, rows: term.rows })
    if (current !== c.number) return
    if (queued.length) flush()
  } catch (e) {
    shell = null
    ended = true
    term.write(`\r\n${t(dict, 'terminal.failed', { why: String(e) })}\r\n`)
  } finally {
    opening = false
  }
}

function endedShell(number) {
  if (number !== current) return
  shell = null
  ended = true
  term.write(`\r\n${t(dict, 'terminal.ended')}\r\n`)
}

// The user's keys go to the shell in their order, one write at a time.
let queued = []
let writing = false

function keys(bytes) {
  if (shell === null) {
    // Keys while the shell starts wait for it; a key after it ended opens a new one, and is
    // not sent.
    if (opening) queued.push(...bytes)
    else if (ended) open()
    return
  }
  queued.push(...bytes)
  flush()
}

async function flush() {
  if (writing || shell === null || !queued.length) return
  writing = true
  const data = queued
  queued = []
  try {
    await I.invoke('pty_write', { id: shell, data })
  } catch {
    // The shell ended meanwhile; its end says so.
  } finally {
    writing = false
    if (queued.length) flush()
  }
}

toggle.addEventListener('click', () => setPane(pane === 'collapsed' ? 'open' : 'collapsed'))
max.addEventListener('click', () => setPane(pane === 'max' ? 'open' : 'max'))
close.addEventListener('click', async () => {
  const s = shell
  shell = null
  ended = false
  current = null
  queued = []
  if (s !== null) await I.invoke('pty_close', { id: s }).catch(() => {})
  term?.reset()
  await setPane('collapsed')
})

// The handle: dragged, the pane's height follows the mouse (by the screen's coordinates, since
// this view itself moves as it grows), asked once a frame; let go, the pane ends where the last
// move put it. The client clamps it.
let drag = null
let frame = 0
const heightAt = e => drag.h + (drag.y - e.screenY)
handle.addEventListener('pointerdown', e => {
  if (e.button !== 0) return
  try {
    handle.setPointerCapture(e.pointerId)
  } catch {
    // A pointer the page no longer has; the moves still come while the button is down.
  }
  drag = { y: e.screenY, h: innerHeight, at: innerHeight }
  e.preventDefault()
})
handle.addEventListener('pointermove', e => {
  if (!drag) return
  drag.at = heightAt(e)
  if (!frame) frame = requestAnimationFrame(() => {
    frame = 0
    if (drag) setPane('open', drag.at)
  })
})
const done = e => {
  if (!drag) return
  const h = drag.at
  drag = null
  cancelAnimationFrame(frame)
  frame = 0
  handle.releasePointerCapture?.(e.pointerId)
  setPane('open', h)
}
handle.addEventListener('pointerup', done)
handle.addEventListener('pointercancel', done)

// The client's menu item and key set the pane without this document; it tells it so.
window.addEventListener('workriver-pane', e => apply(e.detail))

render()
