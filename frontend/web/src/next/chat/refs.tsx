// The page's drawing of an id in a message's text (page.md 3.4 (a), decision 133): in prose,
// every reference (`<#task:ID>`, `<@agent:ID>`, `<@human>`) and every bare full id is drawn as
// its chip, by the names map the page of messages came with; inside code an id is shown as
// written, with a hint on hover and on focus that says what it names. An id that names nothing
// the reader may read is "not here": its first 8 characters, quiet, no title, no link. A reader
// who gets no map (a blind worker, R8) sees the ids as written.
import { createContext, useContext, type ComponentProps, type ReactNode } from 'react'
import type { Components, ExtraProps } from 'react-markdown'
import { visible } from '@/content/visible'
import { Who } from '@/agents/Mark'
import { firstSentence } from '@/content/first'
import { notProse } from '@/content/inProse'
import { cn } from '@/lib/utils'
import { Tip } from '@/ui/Tip'
import type { Address } from '../app/address'
import { go, goToTask, goToView } from '../app/route'
import { ShowWork } from '../app/showConversation'
import type { Agent, Name, Names } from '../api/wire'
import { useChatText } from './text'

/** A full id (data.md 3): lower-case 8-4-4-4-12, not part of a longer run of letters, digits and hyphens (views/names.rs `ids_in`). */
const ID = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
const BARE = `(?<![A-Za-z0-9-])(${ID})(?![A-Za-z0-9-])`
/** A reference of chat.md 2, or a bare id. */
const REFERENCE = new RegExp(`<#task:(${ID})>|<@agent:(${ID})>|<@human>|${BARE}`, 'g')
const IN_CODE = new RegExp(BARE, 'g')

/** What the chips of a conversation look up: its project, the names of its texts' ids, its agents. */
export interface Lookup {
  project: string
  names: Names | undefined
  /** Undefined until read: an agent not read yet is drawn by its id. */
  agents: ReadonlyMap<string, Agent> | undefined
}

export const RefsContext = createContext<Lookup | null>(null)

function useLookup(): Lookup {
  const l = useContext(RefsContext)
  if (!l) throw new Error('a message is drawn inside its conversation')
  return l
}

type MdNode = { type: string; value?: string; children?: MdNode[]; data?: { hName: string; hProperties: Record<string, string> } }

/** The references and bare ids of a text, in order: what each names, its form, where it stands. */
const found = (text: string) =>
  [...text.matchAll(REFERENCE)].map(m => {
    const [written, task, agent, bare] = m
    return { id: task ?? agent ?? bare ?? '', form: task ? 'task' : agent ? 'agent' : bare ? 'bare' : 'human', written, at: m.index }
  })

/** A remark plugin: the references and bare ids in prose become `wr-ref` elements; links and code keep their text. */
function references() {
  const walk = (node: MdNode) => {
    if (!node.children || notProse(node.type)) return
    node.children = node.children.flatMap(c => {
      if (c.type !== 'text') {
        walk(c)
        return [c]
      }
      const text = c.value ?? ''
      const out: MdNode[] = []
      let at = 0
      for (const r of found(text)) {
        if (r.at > at) out.push({ type: 'text', value: text.slice(at, r.at) })
        out.push({ type: 'wrRef', children: [], data: { hName: 'wr-ref', hProperties: { dataId: r.id, dataForm: r.form, dataWritten: r.written } } })
        at = r.at + r.written.length
      }
      if (out.length === 0) return [c]
      if (at < text.length) out.push({ type: 'text', value: text.slice(at) })
      return out
    })
  }
  return (tree: unknown) => walk(tree as MdNode)
}

/** The task's, intent's or agent's name and title, as one line of text (a hint, a chip's label). */
function label(n: Name, t: ReturnType<typeof useChatText>['t']): string {
  switch (n.kind) {
    case 'task':
    case 'intent':
      return `${n.name} ${n.title}${n.earlier ? ` · ${t('chip.earlier')}` : ''}`
    case 'agent':
      return n.name
    case 'not_here':
      return t('chip.notHere')
    default:
      throw new Error(`a name the service does not send: ${(n satisfies never as Name).kind}`)
  }
}

/** Where a chip leads (3.4's table): the task's node and thread, the intent, the agent's line. */
function target(n: Name, id: string, l: Lookup): Address | undefined {
  switch (n.kind) {
    case 'task':
      return { kind: 'intent', project: n.project, intent: n.intent, task: id }
    case 'intent':
      return { kind: 'intent', project: n.project, intent: id }
    case 'agent': {
      const a = l.agents?.get(id)
      if (a?.intent) return { kind: 'intent', project: a.project, intent: a.intent, view: 'agents', agent: id }
      return a?.role === 'manager' ? { kind: 'project', project: a.project, view: 'manager' } : undefined
    }
    case 'not_here':
      return undefined
    default:
      throw new Error(`a name the service does not send: ${(n satisfies never as Name).kind}`)
  }
}

/** An id that names nothing the reader may read: its first 8 characters, quiet, no title, no link. */
export function NotHere({ id }: { id: string }) {
  const { t } = useChatText()
  return (
    <span className="text-ink-2" data-chip="not_here">
      <span className="font-mono text-[0.92em]">{id.slice(0, 8)}</span> <span className="text-[0.85em]">{t('chip.notHere')}</span>
    </span>
  )
}

/** An agent the page has no name for: "not here" once the agents are read, its id alone before. */
export function Unnamed({ id }: { id: string }) {
  return useLookup().agents === undefined ? <span className="font-mono" data-chip="not_read">{id.slice(0, 8)}</span> : <NotHere id={id} />
}

/**
 * An id as its chip, never broken: a title is cut at 12 em, its whole text a hint on hover and on
 * focus. `whole`: the title is not cut (a thread's head, which has the line to itself).
 */
export function Chip({ id, n, whole = false }: { id: string; n: Name; whole?: boolean }) {
  const { t } = useChatText()
  const l = useLookup()
  const show = useContext(ShowWork)
  if (n.kind === 'not_here') return <NotHere id={id} />
  const to = target(n, id, l)
  const body: ReactNode =
    n.kind === 'agent' ? (
      <>
        <Who name={n.name} />
        <span className="font-mono">{visible(n.name)}</span>
      </>
    ) : (
      <>
        <span className="flex-none font-mono">{n.name}</span> <span className={cn('min-w-0', !whole && 'max-w-[12em] truncate')}>{visible(n.title)}</span>
        {n.earlier && <span className="flex-none text-ink-2"> · {t('chip.earlier')}</span>}
      </>
    )
  const cls = 'ref-chip inline-flex max-w-full items-baseline gap-1 rounded-sm px-1 align-baseline'
  return to === undefined ? (
    <span className={cls} data-chip={n.kind} data-id={id}>
      {body}
    </span>
  ) : (
    <Tip text={whole || n.kind === 'agent' ? null : label(n, t)}>
      <button type="button" className={cn(cls, 'hover:underline')} data-chip={n.kind} data-id={id} onClick={() => {
        if (n.kind === 'task') goToTask(n.project, { id, intent: n.intent })
        else if (n.kind === 'agent') goToView(to)
        else go(to)
        show()
      }}>
        {body}
      </button>
    </Tip>
  )
}

/** A reference or a bare id in prose. */
function Ref({ node }: ExtraProps) {
  const p = node?.properties ?? {}
  return <Referred id={String(p.dataId ?? '')} form={String(p.dataForm ?? '')} written={String(p.dataWritten ?? '')} />
}

function Referred({ id, form, written }: { id: string; form: string; written: string }) {
  const { t } = useChatText()
  const l = useLookup()
  if (form === 'human')
    return (
      <span className="ref-chip rounded-sm px-1" data-chip="human">
        {t('you')}
      </span>
    )
  const n = l.names?.[id]
  // No map (a blind worker), or an id the page found and the service did not: as written.
  if (n === undefined) return <>{written}</>
  return <Chip id={id} n={n} />
}

/** A text drawn as it is written, no Markdown, its references and bare ids as chips. */
export function Refs({ text }: { text: string }) {
  const out: ReactNode[] = []
  let at = 0
  for (const r of found(text)) {
    out.push(visible(text.slice(at, r.at)), <Referred key={r.at} {...r} />)
    at = r.at + r.written.length
  }
  return <>{out}{visible(text.slice(at))}</>
}

/** An id inside code: as written, with what it names as a hint on hover and on focus. */
function IdInCode({ id }: { id: string }) {
  const { t } = useChatText()
  const l = useLookup()
  const n = l.names?.[id]
  if (n === undefined) return <>{id}</>
  return (
    <Tip text={label(n, t)}>
      <span tabIndex={0} className="id-hint" data-hint={n.kind}>
        {id}
      </span>
    </Tip>
  )
}

/** Code, its full ids hinted. */
function Code({ children, node: _, ...rest }: ComponentProps<'code'> & ExtraProps) {
  if (typeof children !== 'string') return <code {...rest}>{children}</code>
  const out: ReactNode[] = []
  let at = 0
  for (const m of children.matchAll(IN_CODE)) {
    if (m.index > at) out.push(children.slice(at, m.index))
    out.push(<IdInCode key={m.index} id={m[1]!} />)
    at = m.index + m[1]!.length
  }
  if (out.length === 0) return <code {...rest}>{children}</code>
  out.push(children.slice(at))
  return <code {...rest}>{out}</code>
}

/** What a message's Markdown adds for the conversation (content/Markdown's `extend`). */
export const CHAT_MARKDOWN = {
  remarkPlugins: [references],
  components: { 'wr-ref': Ref, code: Code } as unknown as Components,
}
/** A topic's: its first sentence is its heading (page.md 7.1). */
export const TOPIC_MARKDOWN = { ...CHAT_MARKDOWN, remarkPlugins: [references, firstSentence] }
