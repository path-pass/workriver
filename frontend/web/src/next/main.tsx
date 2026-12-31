// The new page's entry (docs/design/next/page.md 21.4): the session, the change stream and the
// page. With no session the page is the sign-in page at `/sign-in` and reads nothing.
import { StrictMode, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import '@/i18n'
import '@/i18n/next'
import { applyTheme, readTheme } from '@/theme'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import '@/index.css'
import './app/next.css'
import { http, SIGN_IN } from './api/client'
import { Live } from './api/live'
import { browser, TOKEN_KEY } from './api/session'
import { browserStream, connect } from './api/stream'
import { LiveContext } from './api/useLive'
import { App } from './app/App'
import { refuseDrops } from './app/drops'
import { SignInPage } from './app/SignInPage'
import { Outboxes, OutboxesContext } from './chat/outbox'

applyTheme(readTheme())
refuseDrops(window)

// absent-part: the page-load performance log, the first load's Resource Timing by route template (a route of the next daemon to post it to; perf.md 5, page.md 21.4's `api/http.ts` row)

const d = browser()
const root = createRoot(document.getElementById('root')!)
function show(node: ReactNode) {
  root.render(
    <StrictMode>
      <TooltipProvider delayDuration={400}>{node}</TooltipProvider>
    </StrictMode>,
  )
}

/** The page, under the session kept in the storage. */
function run() {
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
    silent: () => http().silent(),
    works: () => http().works(),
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

if (d.storage.getItem(TOKEN_KEY)) run()
else if (window.location.pathname !== SIGN_IN) window.location.replace(SIGN_IN)
else show(<SignInPage onSignedIn={run} />)
