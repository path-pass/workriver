// The page acts as the user, so it works only with a session, which a one-time link from
// the user's own terminal gives (`workriver open`: the code in the address's fragment is
// exchanged, and taken out of the address). Without one, nothing of the app is shown: only
// how to open it.
//
// Where the session comes from is the caller's (docs/design/next/page.md 21.4): the present
// page gives its own (its sample mode included), the new page its `/api/session`. This
// folder imports nothing of either page.
import { useEffect, useState, type ReactNode } from 'react'
import { Waves } from 'lucide-react'
import { useT } from '@/i18n'
import { Steps } from '@/ui/Steps'

/** Where a page's session comes from, given by the page. */
export interface SessionSource {
  /** Signed in (true) or not (false); a rejection means the service does not answer. */
  start(): Promise<boolean>
  /** Known signed in before asking (a sample with no service). */
  known?: boolean
  /** An event on the window that says this page is not the user any more. */
  signedOut?: string
  /** Keeps the address that was opened, for after the sign-in. */
  remember?(): void
}

export function Session({ source, children }: { source: SessionSource; children: ReactNode }) {
  // null: not known yet; 'down': the service does not answer.
  const [user, setUser] = useState<boolean | 'down' | null>(source.known ? true : null)
  useEffect(() => {
    if (source.known) return
    const check = () => source.start().then(setUser, () => setUser('down'))
    check()
    // A session that ended shows on the next thing the user does.
    if (source.signedOut) window.addEventListener(source.signedOut, check)
    // The link opened in a tab that already shows this page changes only the fragment.
    window.addEventListener('hashchange', check)
    return () => {
      if (source.signedOut) window.removeEventListener(source.signedOut, check)
      window.removeEventListener('hashchange', check)
    }
  }, [source])
  // Signed out: a link to a unit or task opened here is where the sign-in (`workriver open`,
  // in a new tab) lands; and this tab follows once it is back in front.
  useEffect(() => {
    if (user !== false) return
    source.remember?.()
    const again = () => source.start().then(setUser, () => setUser('down'))
    window.addEventListener('focus', again)
    return () => window.removeEventListener('focus', again)
  }, [user, source])
  if (user === true) return children
  if (user === null) return null
  return <SignIn down={user === 'down'} />
}

/** The sign-in page: how to open the page, or that the service does not answer. */
export function SignIn({ down = false }: { down?: boolean }) {
  const { t } = useT()
  return (
    <main className="mx-auto flex min-h-screen max-w-[60ch] flex-col justify-center gap-3 p-6">
      <h1 className="flex items-center gap-2 text-xl font-[650] tracking-[-0.012em]"><Waves aria-hidden size={20} strokeWidth={1.6} />{t('session.title')}</h1>
      {down
        ? <p role="status" className="text-sm text-ink-2">{t('service.unreachable')}</p>
        : (
          <>
            <p className="text-sm text-ink-2">{t('session.lead')}</p>
            <Steps steps={[{ text: t('session.open'), command: 'workriver open' }]} />
            <p className="text-sm text-ink-2">{t('session.why')}</p>
          </>
        )}
    </main>
  )
}
