// The sign-in page at the origin's one sign-in path, `/sign-in` (client.md 3): how to open the
// page from the command line, and how long its link lasts (the daemon's code life, from one
// place: api/session.ts). When an exchange failed it says why first: a code that got no answer
// can be tried again (it was taken out of the address and is held here only); a refused one
// cannot, and the command gives a new one. No data is read here.
import { Waves } from 'lucide-react'
import { Button } from '@/ui/primitives/button'
import { Steps } from '@/ui/Steps'
import { CODE_LIFE_S } from '../api/session'
import { useAppText } from './text'

export interface Failed {
  why: 'refused' | 'unreachable'
  /** Tries the held code again (an exchange that got no answer). */
  retry?: () => void
  busy?: boolean
}

export function SignInPage({ failed }: { failed?: Failed }) {
  const { t } = useAppText()
  const seconds = CODE_LIFE_S
  return (
    <main className="mx-auto flex min-h-screen max-w-[60ch] flex-col justify-center gap-3 p-6">
      <h1 className="flex items-center gap-2 text-xl font-[650] tracking-[-0.012em]">
        <Waves aria-hidden size={20} strokeWidth={1.6} />
        {t('signIn.title')}
      </h1>
      {failed && (
        <div role="alert" className="flex flex-col items-start gap-2 text-sm text-ink">
          <p>{failed.why === 'unreachable' ? t('signIn.unreachable') : t('signIn.refused', { seconds })}</p>
          {failed.retry && (
            <Button size="sm" variant="outline" disabled={failed.busy} onClick={failed.retry}>
              {t('signIn.retry')}
            </Button>
          )}
        </div>
      )}
      <p className="text-sm text-ink-2">{t('signIn.lead')}</p>
      <Steps steps={[{ text: t('signIn.open'), command: 'workriver open' }]} />
      <p className="text-sm text-ink-2">{t('signIn.why', { seconds })}</p>
    </main>
  )
}
