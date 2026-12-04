// The new page's entry (docs/design/next/page.md 21.4): the session, the change stream and the
// page. With no session the page is the sign-in page at `/sign-in` and reads nothing.
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '@/i18n'
import '@/i18n/next'
import { applyTheme, readTheme } from '@/theme'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import '@/index.css'
import './app/next.css'
import { SIGN_IN } from './api/client'
import { Hub } from './api/live'
import { browser, startSession } from './api/session'
import { browserStream, connect } from './api/stream'
import { HubContext } from './api/useLive'
import { App } from './app/App'
import { SignInPage } from './app/SignInPage'

applyTheme(readTheme())

// absent-part: the page-load performance log, the first load's Resource Timing by route template (a route of the next daemon to post it to; perf.md 5, page.md 21.4's `api/http.ts` row)

async function start() {
  const root = createRoot(document.getElementById('root')!)
  const token = await startSession(browser())
  if (!token) {
    if (window.location.pathname !== SIGN_IN) {
      window.location.replace(SIGN_IN)
      return
    }
    root.render(
      <StrictMode>
        <TooltipProvider delayDuration={400}>
          <SignInPage />
        </TooltipProvider>
      </StrictMode>,
    )
    return
  }
  // Signed in at the sign-in path (a code exchanged there): the page's own home.
  if (window.location.pathname === SIGN_IN) window.history.replaceState(null, '', '/')
  const hub = new Hub(
    { hidden: () => document.visibilityState === 'hidden' },
    () => Date.now(),
    // Another page machine now serves this origin: what is shown is of another machine.
    () => window.location.reload(),
  )
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') hub.shown()
  })
  connect(browserStream(), {
    first: f => hub.first(f),
    notice: n => hub.notice(n),
    lost: () => hub.lost(),
    signedOut: () => window.location.assign(SIGN_IN),
  })
  root.render(
    <StrictMode>
      <TooltipProvider delayDuration={400}>
        <HubContext.Provider value={hub}>
          <App />
        </HubContext.Provider>
      </TooltipProvider>
    </StrictMode>,
  )
}

void start()
