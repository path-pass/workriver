// Settings (page.md 4, the footer): theme, language, sound, desktop notification, each applied at once and kept in
// this browser; and sign out (page.md 21.2 rule 2: sign out before dropping a forward on a
// computer others use): the session ends at the daemon, then here, then the sign-in page.
import { useState } from 'react'
import { LANGS, type Lang } from '@/i18n'
import { notifyWanted, wantNotify } from '@/attention/notice'
import { soundWanted, wantSound } from '@/attention/sound'
import { readTheme, setTheme, THEMES, type Theme } from '@/theme'
import { Button } from '@/ui/primitives/button'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/ui/primitives/dialog'
import { Switch } from '@/ui/primitives/switch'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { RefusalLine } from '../app/frames'
import { Choice } from './forms'
import { useProjectsText } from './text'

export function Settings({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const { t, lang, setLang } = useProjectsText()
  const [theme, pickTheme] = useState<Theme>(readTheme)
  const [sound, setSound] = useState(soundWanted)
  // Off until the user turns it on; the browser's permission is asked only then.
  const [notifying, setNotifying] = useState(notifyWanted)
  const [denied, setDenied] = useState(false)
  const leaving = useAct()
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent closeLabel={t('form.close')} className="max-w-sm">
        <DialogHeader>
          <DialogTitle>{t('prefs.title')}</DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3">
          <Choice
            label={t('prefs.theme')}
            value={theme}
            onChange={v => {
              pickTheme(v)
              setTheme(v)
            }}
            options={THEMES.map(v => ({ value: v, label: t(`prefs.themes.${v}`) }))}
          />
          <Choice label={t('prefs.language')} value={lang} onChange={(v: Lang) => setLang(v)} options={LANGS.map(l => ({ value: l.id, label: l.label }))} />
          <label className="flex items-center justify-between gap-3 text-sm">
            <span>{t('prefs.sound')}</span>
            <Switch
              checked={sound}
              onCheckedChange={on => {
                setSound(on)
                wantSound(on)
              }}
            />
          </label>
          <label className="flex items-center justify-between gap-3 text-sm">
            <span>{t('prefs.notify')}</span>
            <Switch
              checked={notifying}
              onCheckedChange={on => {
                void wantNotify(on).then(ok => {
                  setNotifying(ok)
                  setDenied(on && !ok)
                })
              }}
            />
          </label>
          {denied && <p className="text-xs text-ink-2">{t('prefs.notifyDenied')}</p>}
          <section className="flex flex-col gap-2 border-t border-line pt-3" aria-label={t('prefs.session')}>
            <div className="flex items-center justify-between gap-3">
              <p className="text-xs text-ink-2">{t('prefs.signOutLead')}</p>
              <Button size="sm" variant="outline" disabled={leaving.busy} onClick={() => void leaving.run(() => calls.signOut())}>
                {t('prefs.signOut')}
              </Button>
            </div>
            {leaving.error !== null && <RefusalLine error={leaving.error} />}
          </section>
        </div>
      </DialogContent>
    </Dialog>
  )
}
