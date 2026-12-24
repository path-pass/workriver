// "Needs you" (page.md 7.2): what waits for the user, in five groups in this order: gates,
// requests, messages to you, machines cut off, expired sign-ins. Each group's head
// counts its rows in words; the label carries no number. The rows are in the service's order.
// A row's action is the card's own (one component, one write: W26, W24); a click on its head
// opens it where it is. A request has no action here: it is answered on its card, where it is
// shown whole (page.md 17 P4). A plain list: bounded by what waits, it holds no place. While
// open it changes only by the reader's act (useKept): what arrives waits behind "N new".
import { useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import * as calls from '../api/calls'
import { markRead } from '../api/conversation'
import { useAct } from '../api/act'
import type { Message, Needs as Answer } from '../api/wire'
import { AskHead } from '../chat/cards/Approval'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { TONE } from '../app/roles'
import { go } from '../app/route'
import { NO_VERDICT, Verdicts } from '../chat/cards/Gate'
import { useWritten } from '../chat/cards/written'
import { useChatText } from '../chat/text'
import { Button } from '@/ui/primitives/button'
import { goTo, useNeeds, type AllNeeds } from './shared'
import { useAttentionText } from './text'


export function Needs() {
  const read = useNeeds()
  // Each opening of the list, the first when it is shown, another by its "N new".
  const [opened, setOpened] = useState(0)
  if (read.data === undefined) return read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder />
  return <Opened key={opened} n={read.data} again={() => setOpened(o => o + 1)} />
}

/** The list as it was opened (useKept): a new opening (`again`) is a new one, from the read as it is. */
function Opened({ n, again }: { n: AllNeeds; again: () => void }) {
  const { t } = useAttentionText()
  const [titles] = useState(n.project_titles)
  const gates = useKept(n.gates, g => g.task)
  const approvals = useKept(n.approvals, a => a.approval.id)
  const messages = useKept(n.messages, m => m.id)
  const signIns = useKept(n.sign_in, s => `${s.machine}:${s.harness}`)
  // A machine cut off again is a row of its own beside the settled one.
  const cutOff = useKept(n.cut_off, c => `${c.machine}@${c.since_ms}`)
  const held = gates.held + approvals.held + messages.held + cutOff.held + signIns.held
  const waiting = (g: { shown: { settled: boolean }[] }) => g.shown.filter(s => !s.settled).length
  if (gates.shown.length + approvals.shown.length + messages.shown.length + cutOff.shown.length + signIns.shown.length + held === 0) return <p className="px-4 py-6 text-sm text-ink-2">{t('nothing')}</p>
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-3" data-needs="">
      {/* The "N new" line's place, there from the opening, at zero too: a row that arrives or
          leaves moves none of the rows below it. */}
      <div className="flex h-5 shrink-0 items-center" data-fresh-place="">
        {held > 0 && (
          <button type="button" className="text-xs text-ink underline underline-offset-2" data-fresh="" onClick={again}>
            {t('fresh', { count: held })}
          </button>
        )}
      </div>
      {gates.shown.length > 0 && (
        <Group kind="gates" count={waiting(gates)}>
          {gates.shown.map(({ row: g, settled, here }) => (
            <GateRow key={g.task} g={g} settled={settled} here={here} answered={() => gates.settle(g)} />
          ))}
        </Group>
      )}
      {approvals.shown.length > 0 && (
        <Group kind="approvals" count={waiting(approvals)}>
          {approvals.shown.map(({ row: a, settled }) => (
            <ApprovalRow key={a.approval.id} a={a} settled={settled} />
          ))}
        </Group>
      )}
      {messages.shown.length > 0 && (
        <Group kind="messages" count={waiting(messages)}>
          {messages.shown.map(({ row: m, settled, here }) => (
            <MessageRow key={m.id} m={m} titles={titles} names={n.names} settled={settled} here={here} read={() => messages.settle(m)} />
          ))}
        </Group>
      )}
      {cutOff.shown.length > 0 && (
        <Group kind="cutOff" count={waiting(cutOff)}>
          {cutOff.shown.map(({ row: c, settled }) => (
            <CutOffRow key={`${c.machine}@${c.since_ms}`} c={c} settled={settled} />
          ))}
        </Group>
      )}
      {signIns.shown.length > 0 && (
        <Group kind="signIn" count={waiting(signIns)}>
          <SignIns rows={signIns.shown} />
        </Group>
      )}
    </div>
  )
}

function Group({ kind, count, children }: { kind: 'gates' | 'approvals' | 'messages' | 'cutOff' | 'signIn'; count: number; children: ReactNode }) {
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
 * A group's rows as the list was opened: while it is open it changes only by the reader's act,
 * so no row's action comes under the pointer by itself (page.md 7.2). The rows of the read that
 * were there when it was opened, in the read's order, and in their places the rows drawn that
 * left since, each where it was last drawn, settled (`here`: answered by the reader here,
 * otherwise settled elsewhere); a row that came since is held, counted (`held`). Both until the
 * list is opened again (its "N new", or reopening it).
 */
function useKept<T>(rows: T[], key: (r: T) => string) {
  const [opened] = useState(() => new Set(rows.map(key)))
  const [answered, setAnswered] = useState<ReadonlySet<string>>(new Set())
  // The rows last drawn, in their order.
  const last = useRef<[string, T][]>([])
  const present = new Set(rows.map(key))
  const admitted = rows.filter(row => opened.has(key(row)))
  const shown = admitted.map(row => ({ row, settled: false, here: false }))
  last.current.forEach(([k, row], at) => {
    if (!present.has(k)) shown.splice(Math.min(at, shown.length), 0, { row, settled: true, here: answered.has(k) })
  })
  const drawn = shown.map(s => [key(s.row), s.row] as [string, T])
  useLayoutEffect(() => {
    last.current = drawn
  })
  return { shown, held: rows.length - admitted.length, settle: (row: T) => setAnswered(m => new Set(m).add(key(row))) }
}

function GateRow({ g, settled, here: mine, answered }: { g: Answer['gates'][number]; settled: boolean; here: boolean; answered: () => void }) {
  const { t } = useChatText()
  const here = useAttentionText()
  // Its answer came back: "pass" stays off until the row read changes (written.ts).
  const w = useWritten(g)
  const draft = useState(NO_VERDICT)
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
        <Done text={here.t(mine ? 'answeredHere' : 'settled')} />
      ) : (
        <Verdicts
          task={g.task}
          off={w.wrote}
          draft={draft}
          took={() => {
            w.took(null)
            answered()
          }}
        />
      )}
    </Row>
  )
}

function ApprovalRow({ a, settled }: { a: Answer['approvals'][number]; settled: boolean }) {
  const here = useAttentionText()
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
          <AskHead kind={request.kind} />
          {a.task !== null && <span className="font-mono">· {a.task.name}</span>}
          <Since at={Date.parse(a.since)} />
        </>
      }
    >
      {/* Answered on its card only, where the request is shown whole (page.md 17 P4). */}
      {request.kind !== 'question' && <p className="truncate font-mono text-xs">{visible(request.summary)}</p>}
      {settled && <Done text={here.t('settled')} />}
      {act.error !== null && <RefusalLine error={act.error} />}
    </Row>
  )
}

function MessageRow({ m, titles, names, settled, here, read }: { m: Message; titles: AllNeeds['project_titles']; names: AllNeeds['names']; settled: boolean; here: boolean; read: () => void }) {
  const { t } = useAttentionText()
  const chat = useChatText()
  const act = useAct()
  const c = m.place.channel
  const author = m.author.kind === 'agent' ? nameOf(names, m.author.agent) : m.author.kind === 'user' ? chat.t('you') : chat.t('workriver')
  const place = c.kind === 'intent' ? nameOf(names, c.id) : t('projectChannel', { project: visible(titles[c.id] ?? c.id) })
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
        <Done text={t(here ? 'readHere' : 'settled')} />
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

/** A machine cut off with work waiting for it. No control: workriver cannot know why. */
function CutOffRow({ c, settled }: { c: Answer['cut_off'][number]; settled: boolean }) {
  const { t } = useAttentionText()
  const { when } = useChatText()
  return (
    <Row
      kind="cut_off"
      id={c.machine}
      to={() => go({ kind: 'machines', machine: c.machine })}
      head={
        <>
          <span className="font-mono text-ink">{visible(c.name)}</span>
          <span className={settled ? undefined : TONE.hold}>{t('cutOff', { when: when(c.since_ms) })}</span>
          <span>· {t('waitingAgents', { count: c.agents })}</span>
        </>
      }
    >
      {settled && <Done text={t('settled')} />}
    </Row>
  )
}

/** The expired sign-ins, each by its machine's name (read only while there is one). */
function SignIns({ rows }: { rows: { row: Answer['sign_in'][number]; settled: boolean }[] }) {
  const { t } = useAttentionText()
  const machines = useLive('needs:machines', ['projects'], () => calls.machines())
  const name = (id: string) => machines.data?.items.find(x => x.id === id)?.name ?? id
  return (
    <>
      {rows.map(({ row: r, settled }) => (
        <Row
          key={`${r.machine}:${r.harness}`}
          kind="sign_in"
      id={`${r.machine}:${r.harness}`}
          to={() => go({ kind: 'machines', machine: r.machine })}
          head={
            <>
              <span className="text-ink">{t('signIn', { harness: visible(r.harness), machine: visible(name(r.machine)) })}</span>
              <span>· {t('agents', { count: r.agents })}</span>
              <Since at={r.since_ms} />
            </>
          }
        >
          {settled ? <Done text={t('settled')} /> : <p className="text-xs text-ink-2">{t('noControl')}</p>}
        </Row>
      ))}
    </>
  )
}
