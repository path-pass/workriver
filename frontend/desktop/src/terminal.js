// The terminal's pane (client.md 2 and 4, decisions 139 and 146): its bar, the button that opens
// and collapses it, the handle dragged for its height, and xterm.js on the client's own pty.
// This document is the only one that reaches the pty's commands and the pane's one; it starts no
// program of its own and reads nothing the shell prints but to draw it.
//
// Everything here belongs to one shell generation (`gen`): the open's reply, the shell's output,
// the keys waiting to be written, and the terminal's replies to what the shell printed. What
// arrives for a generation that is no longer the current one is dropped; nothing of one reaches
// the next. Only the user's keys, paste and input method reach a shell, and only they open one.
import { Terminal } from './vendor/xterm.mjs'
import { FitAddon } from './vendor/addon-fit.mjs'
import { WebglAddon } from './vendor/addon-webgl.mjs'
import { pick, said, t } from './i18n.js'
import { told } from './told.js'

const dict = pick()
const I = window.__TAURI_INTERNALS__
const $ = id => document.getElementById(id)
const [handle, toggle, max, close, screen, reach, saved] = ['handle', 'toggle', 'max', 'close', 'screen', 'reach', 'saved'].map($)
const encoder = new TextEncoder()

$('name').textContent = t(dict, 'terminal.bar')
handle.title = t(dict, 'terminal.resize')
close.title = close.ariaLabel = t(dict, 'terminal.close')

/** The most of the user's input one write carries. */
const CHUNK = 16 * 1024
/** The bracketed paste's two marks (client.md 4, check 7). */
const PASTE_START = '\x1b[200~'
const PASTE_END = '\x1b[201~'
/** The terminal's own replies a running shell gets, and no other (client.md 4, check 7): the
 * cursor's position (`CSI 6 n`), and the device's attributes, primary and secondary (`CSI c`,
 * `CSI > c`): what a shell's line editor and a full-screen editor ask. */
const REPLIES = [/^\x1b\[\d+;\d+R$/, /^\x1b\[\?[\d;]*c$/, /^\x1b\[>[\d;]*c$/]
/** The most of the terminal's replies that wait to be written (a reply is a few bytes): beyond
 * it the shell takes no input, and a reply is dropped rather than kept. */
const REPLY_ROOM = 1024

/** The pane as the client last set it: `collapsed`, `open` or `max`. */
let pane = 'collapsed'
/** The client's number of the state `pane` is of: it counts them. */
let newest = 0
let term = null
let fit = null
/** The current shell generation, or none: `{ n, id, state, queue, writing, replies }`, where
 * `state` is `opening` (asked for, its number not known yet), `open` or `ended`; `queue` holds
 * `{ bytes, reply }` pieces waiting to be written, and `replies` the bytes of the replies among
 * them. */
let gen = null
/** The generation whose output xterm.js is parsing now: the terminal's replies are its. */
let parsing = null
/** Settles once xterm.js has parsed the last output given to it. */
let drawn = Promise.resolve()
/** The data xterm.js gives next is the user's (its own word for it). */
let user = false
/** xterm.js tells the user's input from its own: without it nothing but a paste is the user's. */
let hooked = false
/** Closes under way: from the close button's click until the client collapsed the pane,
 * nothing opens a shell. */
let closing = 0
/** The frame an opening pane scheduled to start a shell: a close cancels it. */
let openFrame = 0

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

/** Shows a state of the pane, the answer to `pane_set` or the client's word of its own menu item: the
 * two come by two ways, and one that comes after a newer is dropped. */
function apply(state) {
  if (state.n < newest) return
  newest = state.n
  pane = state.pane
  render()
  if (pane !== 'collapsed') {
    make()
    cancelAnimationFrame(openFrame)
    openFrame = requestAnimationFrame(() => {
      openFrame = 0
      if (pane === 'collapsed') return
      refit()
      if (gen === null && !closing) open()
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
  // xterm.js says which of its data is the user's (a key, a paste, an input method, a click it
  // reports) and which it made itself (a reply to what the shell printed, a focus report): its
  // core's own event, fired just before the data. Without it nothing typed and no mouse report
  // is taken for the user's, and only a paste (the document's own event) reaches or opens a
  // shell.
  const core = term._core?.coreService
  hooked = Boolean(core?.onUserInput)
  if (hooked) {
    core.onUserInput(() => {
      user = true
      queueMicrotask(() => (user = false))
    })
  }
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
  term.onData(data => {
    const mine = user
    user = false
    if (mine) keys(encoder.encode(data))
    else reply(data)
  })
  // Mouse reports in their binary form: only when the program asked for them, of the user's
  // clicks. xterm.js fires no user-input event for them: they are the user's only while it
  // tells the user's other input.
  term.onBinary(data => {
    if (hooked) keys(Uint8Array.from(data, c => c.charCodeAt(0) & 255))
  })
  // The user's paste is the client's own: taken before xterm.js sees it.
  screen.addEventListener('paste', pasted, true)
  new ResizeObserver(refit).observe(screen)
  // For the client's tests: what the terminal shows.
  window.terminal = term
}

function refit() {
  if (!term || pane === 'collapsed' || screen.clientHeight === 0) return
  const before = [term.cols, term.rows]
  fit.fit()
  const g = gen
  if (g?.state === 'open' && (term.cols !== before[0] || term.rows !== before[1])) resize(g)
}

/** Gives `g`'s shell the terminal's size; one the client refuses is said. */
function resize(g) {
  I.invoke('pty_resize', { id: g.id, cols: term.cols, rows: term.rows }).catch(e => unsent(g, e))
}

/** What was not sent to `g`'s shell, said in the pane while it is the running one. */
function unsent(g, e) {
  if (gen === g && g.state === 'open') term.write(`\r\n${t(dict, 'terminal.unsent', { why: String(e) })}\r\n`)
}

/** Closes shell `id`; answers what the client says was left of it, or nothing. */
function closeShell(id) {
  return I.invoke('pty_close', { id }).catch(() => null)
}

/** Says in the pane what of a closed shell the client could not end (client.md 4, check 8). */
function sayLeft(left) {
  if (left?.shell) term.write(`\r\n${t(dict, 'terminal.left_shell')}\r\n`)
  if (left?.terminal) term.write(`\r\n${t(dict, 'terminal.left_terminal')}\r\n`)
}

/** A new shell generation: the client answers its number at once and starts the shell; its
 * output, or why it did not start, is what reading that number gives. Input and a size given
 * while it starts wait for it in the client (a size is kept, the last one). */
async function open() {
  const g = { id: null, state: 'opening', queue: [], writing: false, replies: 0 }
  gen = g
  const size = [term.cols, term.rows]
  let id
  try {
    id = await I.invoke('pty_open', { cols: size[0], rows: size[1] })
  } catch (e) {
    if (gen === g) fail(g, 'terminal.failed', e)
    return
  }
  if (gen !== g) {
    // Closed, or another opened, while this one was asked for: its shell ends.
    closeShell(id).then(sayLeft)
    return
  }
  g.id = id
  g.state = 'open'
  if (term.cols !== size[0] || term.rows !== size[1]) resize(g)
  read(g)
  flush(g)
}

/** Reads `g`'s output and draws it, a read at a time: the next read is made once xterm.js has
 * parsed what the last one gave, so the shell is read no faster than it is drawn. */
async function read(g) {
  let got = false
  for (;;) {
    let data
    try {
      data = await I.invoke('pty_read', { id: g.id })
    } catch (e) {
      if (gen === g) {
        // Its output cannot be read: said, and the shell closed, rather than waiting forever.
        fail(g, got ? 'terminal.lost' : 'terminal.failed', e)
        closeShell(g.id).then(sayLeft)
      }
      return
    }
    if (gen !== g) return
    const bytes = new Uint8Array(data)
    if (bytes.length === 0) {
      end(g, `\r\n${t(dict, 'terminal.ended')}\r\n`)
      return
    }
    got = true
    parsing = g
    await (drawn = new Promise(done => term.write(bytes, done)))
    if (parsing === g) parsing = null
  }
}

/** `g` ends, with `text` shown; the next key of the user's opens a new shell. */
function end(g, text) {
  g.state = 'ended'
  g.queue = []
  g.replies = 0
  if (parsing === g) parsing = null
  term.write(text)
}

function fail(g, key, e) {
  end(g, `\r\n${t(dict, key, { why: String(e) })}\r\n`)
}

/** The user's input (keys, a paste, an input method's text, a click the program asked to be
 * told of): to the shell of the current generation, in order; while it starts, it waits for it.
 * With no shell, the user's input opens a new one, and is not sent; nothing does while the pane
 * closes. */
function keys(bytes) {
  const g = gen
  if (g && g.state !== 'ended') send(g, bytes, false)
  else if (pane !== 'collapsed' && !closing) open()
}

/** What xterm.js answers by itself to what a shell printed: only [`REPLIES`], only to the
 * running shell whose output it was parsing, on the user's input's path, in order with it; it
 * opens nothing, and is dropped once [`REPLY_ROOM`] of replies wait. */
function reply(data) {
  const g = gen
  if (!g || g.state !== 'open' || parsing !== g || !REPLIES.some(r => r.test(data))) return
  const bytes = encoder.encode(data)
  if (g.replies + bytes.length <= REPLY_ROOM) send(g, bytes, true)
}

/** Queues `bytes` for `g` in pieces of at most [`CHUNK`] and writes them. */
function send(g, bytes, reply) {
  for (let i = 0; i < bytes.length; i += CHUNK) g.queue.push({ bytes: bytes.subarray(i, i + CHUNK), reply })
  if (reply) g.replies += bytes.length
  flush(g)
}

/** Writes what `g` has queued, one write at a time, in order, each at most [`CHUNK`]. */
async function flush(g) {
  if (g.writing || g.state !== 'open' || gen !== g || !g.queue.length) return
  g.writing = true
  let size = 0
  const parts = []
  while (g.queue.length && (size === 0 || size + g.queue[0].bytes.length <= CHUNK)) {
    const p = g.queue.shift()
    if (p.reply) g.replies -= p.bytes.length
    parts.push(p.bytes)
    size += p.bytes.length
  }
  const data = new Uint8Array(size)
  let at = 0
  for (const p of parts) {
    data.set(p, at)
    at += p.length
  }
  try {
    await I.invoke('pty_write', { id: g.id, data: Array.from(data) })
  } catch (e) {
    // Not sent (the client waits for a shell that is starting): said, with what waited behind
    // it, which would not be sent either. A shell that ended says so by its output's end too.
    if (gen === g && g.state === 'open') {
      g.queue = []
      g.replies = 0
      unsent(g, e)
    }
  } finally {
    g.writing = false
    flush(g)
  }
}

/** What the user pasted, with the client's own marks around it when the program asked
 * for a bracketed paste: every mark inside the text is taken out first (again until none is
 * left), so that nothing pasted can end the paste early; line ends become returns, as typed.
 * Then every control character but tab and return: a shell takes them for keys inside a
 * bracketed paste too, and one pasted Ctrl-C leaves it, so that what follows is typed and runs. */
export function forPaste(text, bracketed) {
  let s = text.replace(/\r?\n/g, '\r')
  for (let before = null; before !== s; ) {
    before = s
    s = s.split(PASTE_START).join('').split(PASTE_END).join('')
  }
  s = s.replace(/[\x00-\x08\x0a-\x0c\x0e-\x1f\x7f-\x9f]/g, '')
  return bracketed ? PASTE_START + s + PASTE_END : s
}

function pasted(e) {
  e.preventDefault()
  e.stopImmediatePropagation()
  const text = e.clipboardData?.getData('text/plain')
  if (!text || !term) return
  term.scrollToBottom()
  keys(encoder.encode(forPaste(text, term.modes.bracketedPasteMode)))
}

toggle.addEventListener('click', () => setPane(pane === 'collapsed' ? 'open' : 'collapsed'))
max.addEventListener('click', () => setPane(pane === 'max' ? 'open' : 'max'))
close.addEventListener('click', async () => {
  // From here until the pane is collapsed nothing opens a shell: not the frame an opening pane
  // scheduled, not a key typed while the last output is drawn.
  closing++
  cancelAnimationFrame(openFrame)
  openFrame = 0
  const g = gen
  gen = null
  let closed = null
  if (g) {
    g.state = 'ended'
    g.queue = []
    g.replies = 0
    // One still being asked for closes when its number comes (`open`).
    if (g.id !== null) closed = closeShell(g.id)
  }
  try {
    // What xterm.js still parses of the old output is drawn before the pane is cleared, never
    // after it.
    await drawn
    if (gen === null) term?.reset()
    // What was left of the shell, said after the clearing.
    closed?.then(sayLeft)
    await setPane('collapsed')
  } finally {
    closing--
  }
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
told('workriver-pane', apply)

// A page service that does not answer while its page is there is said here, in the client's own bar
// (client.md 2): the page is left alone.
told('workriver-reach', trouble => {
  reach.textContent = reach.title = said(dict, trouble)
})

// A file the page offered, saved in the account's Downloads folder or not: the page has no word of
// it, so the bar says it for a while.
let savedTimer = 0
told('workriver-saved', file => {
  clearTimeout(savedTimer)
  saved.textContent = saved.title = t(dict, file.saved ? 'saved.done' : 'saved.failed', { name: file.name })
  savedTimer = setTimeout(() => (saved.textContent = saved.title = ''), 10_000)
})

render()
