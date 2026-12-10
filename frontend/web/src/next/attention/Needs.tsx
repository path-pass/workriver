// "Needs you" (page.md 7.2): what waits for the user, in four groups in this order: gates,
// requests, messages to you, expired sign-ins (a machine cut off is N5's). Each group's head
// counts its rows in words; the label carries no number. The rows are in the service's order.
// A row's action is the card's own (one component, one write: W26, W24); a click on its head
// opens it where it is. A request has no action here: it is answered on its card, where it is
// shown whole (page.md 17 P4). A plain list: bounded by what waits, it holds no place.
import { useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import * as calls from '../api/calls'
import { markRead } from '../api/conversation'
import { useAct } from '../api/act'
import type { Message, Needs as Answer } from '../api/types'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { go } from '../app/route'
import { Verdicts } from '../chat/cards/Gate'
import { useWritten } from '../chat/cards/written'
import { useChatText } from '../chat/text'
import { useProjects } from '../projects/shared'
import { Button } from '@/ui/primitives/button'
import { goTo, useNeeds, type AllNeeds } from './shared'
import { useAttentionText } from './text'

const NONE: AllNeeds = { gates: [], approvals: [], messages: [], sign_in: [], names: {} }

export function Needs() {
  const read = useNeeds()
  const { t } = useAttentionText()
  const n = read.data ?? NONE
  const gates = useKept(n.gates, g => g.task)
  const messages = useKept(n.messages, m => m.id)
  if (read.data === undefined) return read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder />
  if (gates.shown.length + n.approvals.length + messages.shown.length + n.sign_in.length === 0) return <p className="px-4 py-6 text-sm text-ink-2">{t('nothing')}</p>
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-3" data-needs="">
      {gates.shown.length > 0 && (
        <Group kind="gates" count={n.gates.length}>
          {gates.shown.map(({ row: g, settled }) => (
            <GateRow key={g.task} g={g} settled={settled} answered={() => gates.settle(g)} />
          ))}
        </Group>
      )}
      {n.approvals.length > 0 && (
        <Group kind="approvals" count={n.approvals.length}>
          {n.approvals.map(a => (
            <ApprovalRow key={a.approval.id} a={a} />
          ))}
        </Group>
      )}
      {messages.shown.length > 0 && (
        <Group kind="messages" count={n.messages.length}>
          {messages.shown.map(({ row: m, settled }) => (
            <MessageRow key={m.id} m={m} names={n.names} settled={settled} read={() => messages.settle(m)} />
          ))}
        </Group>
      )}
      {n.sign_in.length > 0 && (
        <Group kind="signIn" count={n.sign_in.length}>
          <SignIns rows={n.sign_in} />
        </Group>
      )}
    </div>
  )
}

function Group({ kind, count, children }: { kind: 'gates' | 'approvals' | 'messages' | 'signIn'; count: number; children: ReactNode }) {
  const { t } = useAttentionText()
  return (
    <section className="flex flex-col gap-2" data-group={kind}>
      <h3 className="text-xs text-ink-2">{t(`groups.${kind}`, { count })}</h3>
      <ul className="flex flex-col gap-2">{children}</ul>
    </section>
  )
}

/** A row: its head opens it where it is; under it, what it says and its action. */
function Row({ kind, id, to, head, children }: { kind: string; id: string; to: () => void; head: ReactNode; children?: ReactNode }) {
  const { t } = useAttentionText()
  return (
    <li className="flex flex-col gap-1.5 rounded-sm border border-line px-3 py-2" data-row={kind} data-id={id}>
      <button type="button" className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 text-left text-xs text-ink-2 hover:text-ink" title={t('open')} onClick={to}>
        {head}
      </button>
      {children}
    </li>
  )
}

/** A row answered here, kept in its place: what was done, and no action. */
function Done({ text }: { text: string }) {
  return (
    <p className="text-xs text-ink-2" data-done="">
      {text}
    </p>
  )
}

function Since({ at }: { at: number }) {
  const { t } = useAttentionText()
  const { when } = useChatText()
  return <span>· {t('since', { when: when(at) })}</span>
}

/**
 * A group's rows as the service gives them, and in their places the rows answered here that
 * left since: each stays where it was last drawn, settled, until the list is opened again (so
 * the next row's action does not come under the pointer within a read of the click).
 */
function useKept<T>(rows: T[], key: (r: T) => string) {
  const [kept, setKept] = useState<ReadonlyMap<string, T>>(new Map())
  const last = useRef<string[]>([])
  const present = new Set(rows.map(key))
  const shown = rows.map(row => ({ row, settled: false }))
  const gone = [...kept]
    .filter(([k]) => !present.has(k))
    .map(([k, row]) => ({ row, at: last.current.indexOf(k) }))
    .sort((a, b) => a.at - b.at)
  for (const g of gone) shown.splice(Math.min(Math.max(g.at, 0), shown.length), 0, { row: g.row, settled: true })
  const order = shown.map(s => key(s.row))
  useLayoutEffect(() => {
    last.current = order
  })
  return { shown, settle: (row: T) => setKept(m => new Map(m).set(key(row), row)) }
}

function GateRow({ g, settled, answered }: { g: Answer['gates'][number]; settled: boolean; answered: () => void }) {
  const { t } = useChatText()
  const here = useAttentionText()
  // Its answer came back: "pass" stays off until the row read changes (written.ts).
  const w = useWritten(g)
  return (
    <Row
      kind="gate"
      id={g.task}
      to={() => go({ kind: 'intent', project: g.project, intent: g.intent, task: g.task, message: g.card })}
      head={
        <>
          <span className="font-mono text-ink">{g.name}</span>
          <span>
            {t('head.kinds.gate')}: <span className="text-ink">{visible(g.title)}</span>
          </span>
          {g.line !== null && <span>· {visible(g.line.title)}</span>}
          <Since at={Date.parse(g.since)} />
        </>
      }
    >
      {settled ? (
        <Done text={here.t('answeredHere')} />
      ) : (
        <Verdicts
          task={g.task}
          off={w.wrote}
          took={() => {
            w.took(null)
            answered()
          }}
        />
      )}
    </Row>
  )
}

function ApprovalRow({ a }: { a: Answer['approvals'][number] }) {
  const { t } = useChatText()
  const act = useAct()
  const request = a.approval
  // Its card is where the request is shown: read once, on the click, for its place.
  const open = () => void act.run(async () => goTo((await calls.message(request.card)).message))
  return (
    <Row
      kind="approval"
      id={request.id}
      to={open}
      head={
        <>
          <b className="font-mono font-[600] text-ink">{visible(a.agent_name)}</b>
          {request.kind !== 'denied' && <span>{t(`ask.head.${request.kind}`)}</span>}
          {request.kind === 'denied' && <span>{t('ask.head.denied')}</span>}
          {a.task !== null && <span className="font-mono">· {a.task.name}</span>}
          <Since at={Date.parse(a.since)} />
        </>
      }
    >
      {/* Answered on its card only, where the request is shown whole (page.md 17 P4). */}
      {request.kind !== 'question' && <p className="truncate font-mono text-xs">{visible(request.summary)}</p>}
      {act.error !== null && <RefusalLine error={act.error} />}
    </Row>
  )
}

function MessageRow({ m, names, settled, read }: { m: Message; names: AllNeeds['names']; settled: boolean; read: () => void }) {
  const { t } = useAttentionText()
  const chat = useChatText()
  const projects = useProjects()
  const act = useAct()
  const c = m.place.channel
  const author = m.author.kind === 'agent' ? nameOf(names, m.author.agent) : m.author.kind === 'user' ? chat.t('you') : chat.t('workriver')
  const place = c.kind === 'intent' ? nameOf(names, c.id) : t('projectChannel', { project: visible(projects.data?.items.find(p => p.id === c.id)?.title ?? c.id) })
  return (
    <Row
      kind="message"
      id={m.id}
      to={() => goTo(m)}
      head={
        <>
          <b className="font-[600] text-ink">{author}</b>
          <span>· {place}</span>
          <Since at={Date.parse(m.created_at)} />
        </>
      }
    >
      <p className="truncate text-sm">{visible(m.text.split('\n')[0]!)}</p>
      {settled ? (
        <Done text={t('readHere')} />
      ) : (
        <div className="flex items-center gap-2">
          <Button
            size="sm"
            variant="outline"
            disabled={act.busy}
            title={t('markReadNote')}
            onClick={() => void act.run(() => markRead({ channel: c.kind, id: c.id, root: m.place.root ?? undefined }, m.pos)).then(r => r !== null && read())}
          >
            {t('markRead')}
          </Button>
          {act.error !== null && <RefusalLine error={act.error} />}
        </div>
      )}
    </Row>
  )
}

/** An id's page name, as the answer names it; the id itself when it is not here. */
function nameOf(names: AllNeeds['names'], id: string): string {
  const n = names[id]
  return n !== undefined && n.kind !== 'not_here' ? visible(n.name) : id
}

/** The expired sign-ins, each by its machine's name (read only while there is one). */
function SignIns({ rows }: { rows: Answer['sign_in'] }) {
  const { t } = useAttentionText()
  const machines = useLive('needs:machines', ['projects'], () => calls.machines())
  const name = (id: string) => machines.data?.items.find(x => x.id === id)?.name ?? id
  return (
    <>
      {rows.map(r => (
        <Row
          key={`${r.machine}:${r.harness}`}
          kind="sign_in"
      id={`${r.machine}:${r.harness}`}
          to={() => go({ kind: 'machines', machine: r.machine })}
          head={
            <>
              <span className="text-ink">{t('signIn', { harness: r.harness, machine: visible(name(r.machine)) })}</span>
              <span>· {t('agents', { count: r.agents })}</span>
              <Since at={r.since_ms} />
            </>
          }
        >
          <p className="text-xs text-ink-2">{t('noControl')}</p>
        </Row>
      ))}
    </>
  )
}
