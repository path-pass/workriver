// Settings (page.md 4, the footer): theme, language, sound. Each applies at once and is kept
// in this browser.
import { useState } from 'react'
import { LANGS, type Lang } from '@/i18n'
import { soundWanted, wantSound } from '@/attention/sound'
import { readTheme, setTheme, THEMES, type Theme } from '@/theme'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/ui/primitives/dialog'
import { Switch } from '@/ui/primitives/switch'
import { Choice } from './forms'
import { useProjectsText } from './text'

export function Settings({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const { t, lang, setLang } = useProjectsText()
  const [theme, pickTheme] = useState<Theme>(readTheme)
  const [sound, setSound] = useState(soundWanted)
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
        </div>
      </DialogContent>
    </Dialog>
  )
}
