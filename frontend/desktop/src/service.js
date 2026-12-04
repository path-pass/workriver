// The bundled "service not running" document (client.md 3): it says why the daemon's page is
// not shown and offers what the client can do. Its two commands are the client's own; nothing
// else on this page can reach them, and this page reaches nothing else.
import { pick, t } from './i18n.js'

const dict = pick()
const main = document.getElementById('main')
const invoke = (cmd, args = {}) => window.__TAURI_INTERNALS__.invoke(cmd, args)

function el(tag, text, cls) {
  const e = document.createElement(tag)
  if (text !== undefined) e.textContent = text
  if (cls) e.className = cls
  return e
}

function button(key, act) {
  const b = el('button', t(dict, key))
  b.addEventListener('click', async () => {
    for (const x of main.querySelectorAll('button')) x.disabled = true
    b.textContent = t(dict, key === 'service.start' || key === 'service.start_again' ? 'service.starting' : 'service.checking')
    try {
      render(await act())
    } catch (e) {
      render({ why: { kind: 'unreadable', said: String(e) }, exe: null })
    }
  })
  return b
}

const start = () => button('service.start', () => invoke('service_start'))
const startAgain = () => button('service.start_again', () => invoke('service_start'))
const check = () => button('service.check', () => invoke('service_state', { again: true }))

/** What each reason shows: a title, a text, what was said (a block to copy), and its buttons. */
function parts(why) {
  switch (why.kind) {
    case 'looking': return { title: 'service.looking' }
    case 'agent_shell': return { title: 'service.agent_shell.title', text: 'service.agent_shell.text' }
    case 'not_installed': return { title: 'service.not_installed.title', text: 'service.not_installed.text', block: why.install, buttons: [check()] }
    case 'login_shell': return { title: 'service.login_shell.title', text: 'service.login_shell.text', block: why.said, buttons: [check()] }
    case 'untrusted': return { title: 'service.untrusted.title', text: 'service.untrusted.text', vars: { path: why.path }, block: why.why, buttons: [check()] }
    case 'setting': return { title: 'service.setting.title', text: 'service.setting.text', vars: { name: why.name } }
    case 'not_running': return { title: 'service.not_running.title', text: 'service.not_running.text', buttons: [start()] }
    case 'starting': return { title: 'service.starting.title', text: 'service.starting.text', buttons: [check()] }
    case 'unreadable': return { title: 'service.unreadable.title', block: why.said, buttons: [check()] }
    case 'sign_in_refused': return { title: 'service.sign_in_refused.title', block: why.said, buttons: [check()] }
    case 'not_the_daemons': return { title: 'service.not_the_daemons.title', text: 'service.not_the_daemons.text', buttons: [check()] }
    case 'refused': return { title: 'service.refused.title', block: why.words, buttons: [check()] }
    case 'deadline': return { title: 'service.deadline.title', text: 'service.deadline.text', vars: { seconds: why.seconds }, block: why.log, buttons: [startAgain()] }
    case 'sign_in_loop': return { title: 'service.sign_in_loop.title', text: 'service.sign_in_loop.text', buttons: [check()] }
    default: return { title: 'service.unreadable.title', block: JSON.stringify(why) }
  }
}

function render(state) {
  const p = parts(state.why)
  main.replaceChildren()
  main.dataset.why = state.why.kind
  main.append(el('h1', t(dict, p.title, p.vars)))
  if (p.text) main.append(el('p', t(dict, p.text, p.vars)))
  if (p.block) main.append(el('pre', p.block))
  if (p.buttons) {
    const row = el('p')
    row.append(...p.buttons)
    main.append(row)
  }
  if (state.exe) main.append(el('p', t(dict, 'service.exe', { exe: state.exe }), 'muted'))
}

render({ why: { kind: 'looking' }, exe: null })
invoke('service_state', { again: false }).then(render, e => render({ why: { kind: 'unreadable', said: String(e) }, exe: null }))
