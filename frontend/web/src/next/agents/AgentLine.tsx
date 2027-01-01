// One agent's line in the list (page.md 5.3), always the same four rows, whatever its state, so
// that nothing under it moves: its mark, name, role and start number; its state; what to know
// (how the user's last act ended, that it may be stuck, one more fact, what waits for it); its
// acts, each in its own place. What is cut is whole on hover or focus of its name, for a screen
// reader, and in the state block of its output (output/StateBlock.tsx). A click shows its output.
import { visible } from '@/content/visible'
import { useEffect, useId, useRef } from 'react'
import { cn } from '@/lib/utils'
import { CopyButton } from '@/ui/CopyButton'
import { Tip } from '@/ui/Tip'
import { Who } from '@/agents/Mark'
import { Superseded } from '../api/client'
import * as calls from '../api/calls'
import type { Agent } from '../api/wire'
import { useAnnounce } from '../app/Announced'
import { Placed } from '../app/Placed'
import { PICKED, TONE } from '../app/roles'
import { roleKey } from './line'
import { LineActs } from './acts'
import { useSaid, type About } from './said'
import { useAgentsText } from './text'

export interface LineProps extends About {
  picked: boolean
  /** Whether its output is open beside the list or under it. */
  open: boolean
  onPick: () => void
  /** Opens what waits for it (the waiting list, in the output view). */
  onWaiting: () => void
}

export function AgentLine({ picked, open, onPick, onWaiting, ...about }: LineProps) {
  const a = about.agent
  const acted = about.acted
  const { t, when } = useAgentsText()
  const s = useSaid(about)
  const id = useId()
  useNews(a.name, s.news, open)
  // The count last shown: a press of it that is down keeps its words.
  const waited = useRef(0)
  if (s.waiting > 0) waited.current = s.waiting
  const facts = [
    ...s.whole.map(f => f.text),
    a.harness && t('facts.harness', { harness: visible(a.harness) }),
    a.model && t('facts.asked', { model: visible(a.model) }),
    a.runs_model ? t('facts.runs', { model: visible(a.runs_model), version: visible(a.runs_version ?? '') }) : t('facts.notReported'),
    t('facts.since', { since: when(a.state_since_ms) }),
  ].filter(Boolean)
  const [fact, ...more] = s.facts
  const stop = (on: Agent) => {
    acted.begin(on)
    void acted.run(() => calls.stopTurn(on.id, { generation: on.generation, turn: on.turn }))
  }
  // It asks to start the agent, whichever start came last: a press the page knows to be stale sends nothing.
  const startAgain = (on: Agent) => {
    acted.begin(a)
    if (on.generation !== a.generation || !s.acts.includes('startAgain')) acted.refuse(new Superseded())
    else void acted.run<unknown>(() => (a.role === 'manager' ? calls.startManagerAgain(a.project) : calls.startTeamAgain(a.intent!)))
  }
  return (
    <li className={cn('group relative border-b border-line px-4 py-2.5', picked && PICKED)} data-agent={a.id} data-row={a.situation.row}>
      <div className="flex h-6 min-w-0 items-center gap-2">
        <Who name={a.name} live={a.state === 'working'} />
        <Tip text={<span className="whitespace-pre-line">{facts.join('\n')}</span>}>
          <button type="button" className={cn('min-w-0 truncate text-left text-sm', picked && 'picked-title')} aria-current={picked || undefined} aria-describedby={id} onClick={onPick} data-pick="">
            {visible(a.name)}
          </button>
        </Tip>
        <span className="flex-none text-xs text-ink-2">{t(roleKey(a) as never)}</span>
        <span className="flex-none font-mono text-[11px] text-ink-2 tabular-nums" data-start="">{t('start', { n: a.generation })}</span>
        <CopyButton text={a.id} aria={t('facts.copyId')} className="ml-auto opacity-0 group-hover:opacity-100 focus-visible:opacity-100" />
      </div>
      <p className="mt-1 flex h-4 min-w-0 items-baseline gap-2 text-xs">
        <span className={cn('min-w-0 flex-1 truncate', s.state?.tone)} data-says="">{s.state?.text}</span>
        {more.length > 0 && (
          <Tip text={<span className="whitespace-pre-line">{more.map(f => f.text).join('\n')}</span>}>
            <span className="flex-none whitespace-nowrap text-ink-2" data-more="">{t('more', { count: more.length })}</span>
          </Tip>
        )}
      </p>
      <div className="mt-0.5 flex h-4 min-w-0 items-baseline gap-1.5 text-xs">
        {s.ended && <span className={cn('flex-none', s.ended.tone)} data-outcome={s.ended.id}>{s.ended.text}</span>}
        {s.stuck && <span className={cn('flex-none font-[600]', TONE.hold)} data-stuck="">{s.stuck}</span>}
        <span className={cn('min-w-0 flex-1 truncate', fact?.tone)} data-fact={fact?.id}>{fact?.text}</span>
        {/* One width whatever the count, so it stays where it is as the count grows. */}
        <Placed name="waiting" link offered={s.waiting > 0} target={null} onAct={onWaiting} className="w-[70px] flex-none text-right tabular-nums text-ink-2">
          {t('waiting', { count: waited.current })}
        </Placed>
      </div>
      <LineActs agent={a} acts={s.acts} waiting={s.waiting} busy={acted.busy} onStop={stop} onStartAgain={startAgain} onClosing={() => acted.begin(a)} onProcesses={onPick} />
      <p id={id} hidden data-whole="">{s.whole.map(f => f.text).join('. ')}</p>
    </li>
  )
}

/** Says what appeared on the line since it was first drawn: how an act ended, "may be stuck"; with its output open, everything when any of it changed. */
function useNews(name: string, news: ReturnType<typeof useSaid>['news'], open: boolean) {
  const { t } = useAgentsText()
  const announce = useAnnounce()
  const was = useRef(news)
  useEffect(() => {
    const before = was.current
    was.current = news
    const texts = open && news.facts !== before.facts
      ? [news.all]
      : [news.ended !== before.ended && news.ended, news.stuck && !before.stuck && t('stuckWhole')].filter(x => !!x)
    for (const text of texts) announce(`${visible(name)}: ${(text as string).replaceAll('\n', '. ')}`)
  }, [news.facts, news.ended, news.stuck])
}
