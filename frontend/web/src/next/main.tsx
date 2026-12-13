// The new page's entry (docs/design/next/page.md 21.4): the session, the change stream and the
// page. With no session the page is the sign-in page at `/sign-in` and reads nothing.
//
// - A sign-in fragment is taken out of the address before its code is posted, on load and when
//   it comes to a page already open (a fragment-only navigation: `hashchange`); a code is
//   posted once in a document, never twice.
// - An exchange that got no answer shows the sign-in page with the reason and "try again",
//   which posts the held code again; a refused one shows the sign-in page.
// - An open page given a new code goes on under the new session (requests read it from the
//   storage); one on the sign-in page starts.
import { StrictMode, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import '@/i18n'
import '@/i18n/next'
import { applyTheme, readTheme } from '@/theme'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import '@/index.css'
import './app/next.css'
import { SIGN_IN } from './api/client'
import { Live } from './api/live'
import { browser, exchange, startSession, takeCode, type Exchange } from './api/session'
import { browserStream, connect } from './api/stream'
import { LiveContext } from './api/useLive'
import { App } from './app/App'
import { SignInPage, type Failed } from './app/SignInPage'
import { Outboxes, OutboxesContext } from './chat/outbox'

applyTheme(readTheme())

// absent-part: the page-load performance log, the first load's Resource Timing by route template (a route of the next daemon to post it to; perf.md 5, page.md 21.4's `api/http.ts` row)

const d = browser()
const root = createRoot(document.getElementById('root')!)
/** The codes posted in this document: each once. */
const posted = new Set<string>()
let running = false

function show(node: ReactNode) {
  root.render(
    <StrictMode>
      <TooltipProvider delayDuration={400}>{node}</TooltipProvider>
    </StrictMode>,
  )
}

/** The page, under the session kept in the storage. */
function run() {
  if (running) return
  running = true
  // Signed in at the sign-in path (a code exchanged there): the page's own home.
  if (window.location.pathname === SIGN_IN) window.history.replaceState(null, '', '/')
  const live = new Live(
    { hidden: () => document.visibilityState === 'hidden' },
    () => Date.now(),
  )
  // What the user sent and the list has not shown written yet: the page's, sent again when the
  // stream is back.
  const outboxes = new Outboxes()
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') live.shown()
  })
  connect(browserStream(), {
    first: () => {
      live.first()
      outboxes.release()
    },
    notice: n => live.notice(n),
    lost: () => live.lost(),
    signedOut: () => window.location.assign(SIGN_IN),
  })
  show(
    <LiveContext.Provider value={live}>
      <OutboxesContext.Provider value={outboxes}>
        <App />
      </OutboxesContext.Provider>
    </LiveContext.Provider>,
  )
}

/** The sign-in page, with what an exchange came to when one failed. */
function signIn(failed?: Failed) {
  show(<SignInPage failed={failed} />)
}

/** What an exchange of `code` came to, for a page not running yet. */
function after(x: Exchange, code: string) {
  // Another build: the page runs stopped, saying so (build.ts); it reads and sends nothing.
  if ('token' in x || 'stopped' in x) return run()
  if ('refused' in x) return signIn({ why: 'refused' })
  const retry = () => {
    signIn({ why: 'unreachable', retry, busy: true })
    void exchange(d, code).then(y => after(y, code))
  }
  signIn({ why: 'unreachable', retry })
}

/** A code that came to this document after it loaded (a new `open` link in this tab); a stopped page takes none and posts nothing (session.ts). */
async function fresh() {
  const code = takeCode(d)
  if (!code || posted.has(code)) return
  posted.add(code)
  const x = await exchange(d, code)
  // Running: it goes on, under the new session when there is one.
  if (!running) after(x, code)
}

async function start() {
  window.addEventListener('hashchange', () => void fresh())
  const s = await startSession(d, posted)
  if (s.kind === 'session' || s.kind === 'stopped') return run()
  if (s.kind === 'failed' && s.why === 'unreachable' && s.code) {
    const x: Exchange = { unreachable: true }
    return after(x, s.code)
  }
  if (window.location.pathname !== SIGN_IN) {
    window.location.replace(SIGN_IN)
    return
  }
  signIn(s.kind === 'failed' ? { why: s.why } : undefined)
}

void start()
