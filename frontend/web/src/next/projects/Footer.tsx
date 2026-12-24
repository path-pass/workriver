// The left column's footer, on both levels (page.md 4): one row, "machines" (its trouble said
// in words, in orange: how many are cut off, or have a harness whose sign-in expired; kinds that
// differ, how many machines in all) and "settings", an icon, at its right end. One never connected is no
// trouble: said quietly, and only when there is none. The row has one height and its buttons
// one place: the words take the room left and are cut there, after their number, whole on hover and
// on focus.
import { Monitor, SlidersHorizontal } from 'lucide-react'
import { cn } from '@/lib/utils'
import { Tip } from '@/ui/Tip'
import type { ProjectList } from '../api/wire'
import { PICKED } from '../app/roles'
import { useProjectsText } from './text'

function trouble(n: ProjectList) {
  if (n.cut_off_machines > 0 && n.signed_out_machines > 0) return { kind: 'troubled' as const, count: n.troubled_machines }
  if (n.cut_off_machines > 0) return { kind: 'cutOff' as const, count: n.cut_off_machines }
  if (n.signed_out_machines > 0) return { kind: 'signedOut' as const, count: n.signed_out_machines }
  return n.unconnected_machines > 0 ? { kind: 'unconnected' as const, count: n.unconnected_machines } : null
}

export function Footer({ machinesOpen, openMachines, openSettings, counts }: { machinesOpen: boolean; openMachines: () => void; openSettings: () => void; counts?: ProjectList }) {
  const { t } = useProjectsText()
  const said = counts ? trouble(counts) : null
  const words = said ? t(`footer.${said.kind}`, { count: said.count }) : null
  return (
    <div data-footer className="flex flex-none items-center border-t border-rail-line px-2 py-1.5">
      <Tip text={words && `${t('footer.machines')} ${words}`}>
        <button
          type="button"
          aria-current={machinesOpen ? 'page' : undefined}
          className={cn('row flex h-7 min-w-0 items-center gap-1 rounded-sm px-2 text-xs', machinesOpen ? cn(PICKED, 'text-rail-ink') : 'text-rail-ink-2 hover:text-rail-ink')}
          onClick={openMachines}
        >
          <Monitor aria-hidden size={15} strokeWidth={1.4} className="flex-none" />
          <span className="picked-title flex-none">{t('footer.machines')}</span>
          {said && (
            <span className={cn('min-w-0 truncate', said.kind !== 'unconnected' && 'text-hold')} data-trouble={said.kind}>
              {words}
            </span>
          )}
        </button>
      </Tip>
      <Tip text={t('footer.settings')}>
        <button type="button" aria-label={t('footer.settings')} className="row ml-auto flex size-7 flex-none items-center justify-center rounded-sm text-rail-ink-2 hover:text-rail-ink" onClick={openSettings}>
          <SlidersHorizontal aria-hidden size={15} strokeWidth={1.4} />
        </button>
      </Tip>
    </div>
  )
}
