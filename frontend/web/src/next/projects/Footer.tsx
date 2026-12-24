// The left column's footer, on both levels (page.md 4): one row, "machines" (its trouble said
// in words, in orange: how many are cut off, or have a harness whose sign-in expired; kinds that
// differ, how many machines in all) and "settings", an icon, at its right end. One never connected is no
// trouble: said quietly, and only when there is none. The row has one height and its buttons
// one place, whatever is said: "machines" has all the room left of the settings. In it the words
// after the number are cut first, then the icon and its gap give way; the number is never cut. The
// whole on hover and on focus. A press is on the button itself and not on the words in it: words
// that go while they are pressed would take the click with them.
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

/** Where the number ends in the words of any language: up to there nothing is cut. */
const numberEnd = (words: string, count: number) => words.indexOf(String(count)) + String(count).length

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
          className={cn('row flex h-7 min-w-0 flex-1 items-center rounded-sm px-2 text-xs whitespace-pre *:pointer-events-none', machinesOpen ? cn(PICKED, 'text-rail-ink') : 'text-rail-ink-2 hover:text-rail-ink')}
          onClick={openMachines}
        >
          <span aria-hidden className="flex w-[19px] min-w-0 shrink">
            <Monitor size={15} strokeWidth={1.4} className="min-w-0 shrink" />
          </span>
          <span className="picked-title flex-none">{t('footer.machines')}</span>
          {said && words && (
            <span className={cn('contents', said.kind !== 'unconnected' && 'text-hold')} data-trouble={said.kind}>
              <span className="ml-1 flex-none">{words.slice(0, numberEnd(words, said.count))}</span>
              <span className="min-w-0 shrink-[9999] overflow-hidden text-ellipsis">{words.slice(numberEnd(words, said.count))}</span>
            </span>
          )}
        </button>
      </Tip>
      <Tip text={t('footer.settings')}>
        <button type="button" aria-label={t('footer.settings')} className="row flex size-7 flex-none items-center justify-center rounded-sm text-rail-ink-2 hover:text-rail-ink" onClick={openSettings}>
          <SlidersHorizontal aria-hidden size={15} strokeWidth={1.4} />
        </button>
      </Tip>
    </div>
  )
}
