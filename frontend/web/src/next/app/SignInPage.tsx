import { useRef, useState, type FormEvent } from 'react'
import { Waves } from 'lucide-react'
import { Button } from '@/ui/primitives/button'
import { Input } from '@/ui/primitives/input'
import { browser, signIn, type Failure } from '../api/session'
import { useAppText } from './text'

export function SignInPage({ onSignedIn }: { onSignedIn: () => void }) {
  const { t } = useAppText()
  const name = useRef<HTMLInputElement>(null)
  const password = useRef<HTMLInputElement>(null)
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState<Failure>()

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (busy || !name.current || !password.current) return
    setBusy(true)
    setFailure(undefined)
    const request = signIn(browser(), { name: name.current.value, password: password.current.value })
    password.current.value = ''
    const result = await request
    if (result === 'signedIn' || result === 'stopped') return onSignedIn()
    setBusy(false)
    setFailure(result)
    password.current?.focus()
  }

  return (
    <main className="mx-auto flex min-h-screen max-w-sm flex-col justify-center gap-6 p-6">
      <h1 className="flex items-center gap-2 text-xl font-[650] tracking-[-0.012em]">
        <Waves aria-hidden size={20} strokeWidth={1.6} />
        {t('signIn.title')}
      </h1>
      <form className="flex flex-col gap-4 text-sm" onSubmit={submit}>
        <label className="grid gap-2">
          {t('signIn.name')}
          <Input ref={name} autoComplete="username" autoCapitalize="none" spellCheck={false} required readOnly={busy} />
        </label>
        <label className="grid gap-2">
          {t('signIn.password')}
          <Input ref={password} type="password" autoComplete="current-password" required readOnly={busy} />
        </label>
        {failure && <p role="alert" className="text-destructive">{t(`signIn.${failure}`)}</p>}
        <Button type="submit" disabled={busy}>{t('signIn.submit')}</Button>
      </form>
      <div className="grid gap-2 text-sm text-ink-2">
        <p>{t('signIn.setup')}</p>
        <code className="text-xs text-ink">workriver account password NAME --data DIR</code>
      </div>
    </main>
  )
}
