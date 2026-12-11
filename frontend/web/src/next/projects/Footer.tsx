// The left column's footer, on both levels (page.md 4): one row, "machines" (its trouble said
// in words, in orange, when there is one: how many machines have a harness whose sign-in
// expired) and "settings" at its right end.
import { Monitor, SlidersHorizontal } from 'lucide-react'
import { cn } from '@/lib/utils'
import { PICKED } from '../app/roles'
import { useProjectsText } from './text'

export function Footer({ machinesOpen, openMachines, openSettings, signedOut }: { machinesOpen: boolean; openMachines: () => void; openSettings: () => void; signedOut?: number }) {
  const { t } = useProjectsText()
  return (
    <div className="flex flex-none items-center gap-0.5 border-t border-rail-line px-2 py-1.5">
      <button
        type="button"
        aria-current={machinesOpen ? 'page' : undefined}
        className={cn('row flex h-7 items-center gap-1.5 rounded-sm px-2 text-xs', machinesOpen ? cn(PICKED, 'text-rail-ink') : 'text-rail-ink-2 hover:text-rail-ink')}
        onClick={openMachines}
      >
        <Monitor aria-hidden size={15} strokeWidth={1.4} />
        <span className="picked-title">{t('footer.machines')}</span>
        {/* absent-part: a machine cut off, "· 1 台离线" (GET /api/machines, R3; N5) */}
        {signedOut !== undefined && signedOut > 0 && (
          <span className="text-hold" data-signed-out={signedOut}>
            {t('footer.signedOut', { count: signedOut })}
          </span>
        )}
      </button>
      <button type="button" className="row ml-auto flex h-7 items-center gap-1.5 rounded-sm px-2 text-xs text-rail-ink-2 hover:text-rail-ink" onClick={openSettings}>
        <SlidersHorizontal aria-hidden size={15} strokeWidth={1.4} />
        {t('footer.settings')}
      </button>
    </div>
  )
}
