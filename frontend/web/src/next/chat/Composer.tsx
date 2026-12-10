// The input box (page.md 7.1, 3.4 (b)): Markdown; Enter sends, Shift+Enter a new line; "attach"
// (W32). The recipient is chosen in one place, the chip before the box: a click, or "@" typed
// as the box's first thing, opens the picker (the manager, the teamlead, the intent's workers,
// each with its state; one at most; one that cannot take it greyed with why). An agent named in
// the text is a reference only, and the line under the box says who gets the message. "#"
// opens the completion (the open intent's tasks, then the project's intents). A name typed is
// resolved as the user types and at sending; one that resolves to nothing is sent as written,
// and the line says so. The draft is kept per place across a reload. Sending never waits: the
// message is drawn at once (outbox.ts), and the box is free again.
import { useEffect, useMemo, useRef, useState, type ClipboardEvent, type KeyboardEvent, type ReactNode } from 'react'
import { Paperclip, X } from 'lucide-react'
import { ChipName } from '@/content/Chips'
import { cn } from '@/lib/utils'
import { recall, remember } from '@/lib/storage'
import { Popover, PopoverAnchor, PopoverContent } from '@/ui/primitives/popover'
import * as calls from '../api/calls'
import type { Agent, Message, Resolved } from '../api/types'
import { RefusalLine } from '../app/frames'
import { size } from '../attachments/Files'
import type { Agents } from './agents'
import type { ChannelOf } from './Channel'
import { namedAgents, outgoing, problem, typedNames } from './compose'
import { pendingId, type Outbox } from './outbox'
import { useChatText } from './text'

/** Where the box writes: its place, the name of its intent (`i14`), the task whose thread it is. */
export interface Place extends ChannelOf {
  intentNo?: string
  task?: string
}

type Role = 'manager' | 'teamlead'
/** A recipient: a role, or an agent by id. */
type To = Role | `agent:${string}`

/** The completion's lists of one opening, each once its read answered. */
interface Lists {
  tasks?: Option[]
  intents?: Option[]
}

/** One entry of the "#" completion. */
interface Option {
  name: string
  title: string
}

const draftKey = (p: Place) => `wr.next.draft:${p.intent ? `intent:${p.intent}` : `project:${p.project}`}:${p.root ?? ''}`

function readDraft(p: Place): { text: string; to: To | null } {
  try {
    const d = JSON.parse(recall(draftKey(p)) ?? 'null') as { text?: unknown; to?: unknown } | null
    return { text: typeof d?.text === 'string' ? d.text : '', to: typeof d?.to === 'string' ? (d.to as To) : null }
  } catch {
    return { text: '', to: null }
  }
}

export function Composer({ place, agents, outbox }: { place: Place; agents: Agents; outbox: Outbox }) {
  const { t } = useChatText()
  const owner: Role = place.intent ? 'teamlead' : 'manager'
  const first = useMemo(() => readDraft(place), [place])
  const [text, setText] = useState(first.text)
  const [to, setTo] = useState<To | null>(first.to)
  const [files, setFiles] = useState<File[]>([])
  const [picking, setPicking] = useState(false)
  const [resolved, setResolved] = useState<ReadonlyMap<string, Resolved>>(new Map())
  const [failed, setFailed] = useState<unknown>(undefined)
  const [tried, setTried] = useState(false)
  const [hash, setHash] = useState<{ at: number; query: string; options: Option[]; on: number } | null>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const fileInput = useRef<HTMLInputElement>(null)

  useEffect(() => remember(draftKey(place), JSON.stringify(text === '' && to === null ? null : { text, to })), [place, text, to])

  // The project's agents by name, for the names in the text (an agent named is a reference).
  const named = useMemo(() => [...agents.byId.values()].filter(a => a.project === place.project), [agents.byId, place.project])
  const mentioned = namedAgents(text, named)
  const typed = useMemo(() => [...new Set(typedNames(text).map(f => f.written))], [text])

  // Names typed are resolved as the user types (one read for the names in the box).
  const typedKey = typed.join(',')
  useEffect(() => {
    const missing = typed.filter(n => !resolved.has(n))
    if (missing.length === 0) return
    const timer = setTimeout(() => {
      calls.names(place.project, missing).then(
        got => setResolved(r => new Map([...r, ...got.map(g => [g.name, g] as const)])),
        () => {}, // shown at sending, where it matters: the read is made again there
      )
    }, 250)
    return () => clearTimeout(timer)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- by the names typed
  }, [typedKey, place.project])

  const recipient = to === null ? undefined : to.startsWith('agent:') ? agents.byId.get(to.slice(6)) : undefined
  // Who gets it: the role or the agent picked, or the channel's owner.
  const who = to === null ? t(`role.${owner}`) : to === 'manager' || to === 'teamlead' ? t(`role.${to}`) : (recipient?.name ?? to.slice(6, 14))
  const stop = problem(text, files)

  async function send() {
    setTried(true)
    if (stop !== null) return
    setFailed(undefined)
    let names = resolved
    const missing = typed.filter(n => !names.has(n))
    if (missing.length > 0) {
      try {
        const got = await calls.names(place.project, missing)
        names = new Map([...names, ...got.map(g => [g.name, g] as const)])
        setResolved(names)
      } catch (e) {
        // The box keeps its text: nothing is sent with a name the page could not look up.
        setFailed(e)
        return
      }
    }
    const draft = crypto.randomUUID()
    const sent = outgoing(text, names, named)
    const conversation: calls.Conversation = { channel: place.intent ? 'intent' : 'project', id: place.intent ?? place.project, root: place.root }
    outbox.add({ to: conversation, recipient: to ?? undefined, text: sent, draft, files }, drawn(place, text, to ?? owner, draft))
    setText('')
    setFiles([])
    setTried(false)
    close()
  }

  function onChange(value: string, caret: number) {
    // "@" as the box's first thing opens the picker, and is not kept.
    if (text === '' && value === '@') {
      setPicking(true)
      agents.retry()
      return
    }
    setText(value)
    const before = value.slice(0, caret)
    const m = /(?<![\w#])#([\w-]*)$/.exec(before)
    if (m === null) close()
    else complete(m.index, m[1]!)
  }

  // The completion's lists, read once each time it opens. Each is drawn as soon as it comes:
  // the open intent's tasks (a quick read), and after them the project's intents, whose read is
  // the slower (on `year`, hundreds of ms), so the completion does not wait for it. Never two
  // reads of a list at once: an opening while one is on its way takes its answer.
  const lists = useRef<Lists | null>(null)
  const reading = useRef<{ tasks?: Promise<Option[]>; intents?: Promise<Option[]> }>({})
  function once(which: 'tasks' | 'intents', read: () => Promise<Option[]>): Promise<Option[]> {
    const r = reading.current
    return (r[which] ??= read().finally(() => {
      r[which] = undefined
    }))
  }
  function matching(query: string) {
    const q = query.toLowerCase()
    const all = [...(lists.current?.tasks ?? []), ...(lists.current?.intents ?? [])]
    return all.filter(o => q === '' || o.name.toLowerCase().includes(q) || o.title.toLowerCase().includes(q)).slice(0, 20)
  }
  function shown(at: number, query: string, h: { at: number; on: number } | null) {
    const options = matching(query)
    return { at, query, options, on: h?.at === at ? Math.min(h.on, Math.max(options.length - 1, 0)) : 0 }
  }
  function opened() {
    if (lists.current !== null) return
    const l: Lists = {}
    lists.current = l
    // An answer for an opening that closed is not used.
    const got = (put: () => void) => {
      if (lists.current !== l) return
      put()
      setHash(h => h && shown(h.at, h.query, h))
    }
    const failed = (e: unknown) => {
      if (lists.current !== l) return
      setFailed(e)
      close()
    }
    once('tasks', async () => (place.intent ? (await calls.tasks(place.intent)).map(x => ({ name: `${place.intentNo}#${x.no}`, title: x.title })) : [])).then(o => got(() => (l.tasks = o)), failed)
    once('intents', async () => (await calls.sidebar(place.project)).map(i => ({ name: `i${i.no}`, title: i.title }))).then(o => got(() => (l.intents = o)), failed)
  }
  function complete(at: number, query: string) {
    opened()
    setHash(h => shown(at, query, h))
  }

  function close() {
    setHash(null)
    lists.current = null
  }

  function pick(o: Option) {
    if (hash === null) return
    const end = hash.at + 1 + hash.query.length
    const value = `${text.slice(0, hash.at)}${o.name} ${text.slice(end)}`
    setText(value)
    close()
    const caret = hash.at + o.name.length + 1
    requestAnimationFrame(() => box.current?.setSelectionRange(caret, caret))
  }

  function onKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.nativeEvent.isComposing) return
    if (hash !== null && hash.options.length > 0) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        const n = hash.options.length
        setHash({ ...hash, on: (hash.on + (e.key === 'ArrowDown' ? 1 : n - 1)) % n })
        return
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault()
        pick(hash.options[hash.on]!)
        return
      }
    }
    if (e.key === 'Escape' && hash !== null) {
      e.preventDefault()
      close()
      return
    }
    if (e.key === 'Enter' && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault()
      void send()
    }
  }

  function onPaste(e: ClipboardEvent<HTMLTextAreaElement>) {
    const pasted = [...e.clipboardData.files]
    if (pasted.length === 0) return
    e.preventDefault()
    setFiles(f => [...f, ...pasted])
  }

  const unresolved = typed.filter(n => resolved.get(n)?.kind === 'not_here')
  return (
    <div className="relative flex-none border-t border-line px-3 py-2" data-composer="">
      {hash !== null && hash.options.length > 0 && (
        <ul role="listbox" className="absolute bottom-full left-3 right-3 mb-1 max-h-60 overflow-auto rounded-md border border-line bg-canvas py-1 text-xs shadow-md" data-completion="">
          {hash.options.map((o, k) => (
            <li
              key={o.name}
              role="option"
              aria-selected={k === hash.on}
              className={cn('cursor-pointer px-2 py-1', k === hash.on && 'bg-sunken')}
              onMouseDown={e => {
                e.preventDefault()
                pick(o)
              }}
            >
              <span className="font-mono">{o.name}</span> <span className="text-ink-2">{o.title}</span>
            </li>
          ))}
        </ul>
      )}
      <div className="flex items-start gap-2">
        <Popover
          open={picking}
          onOpenChange={o => {
            setPicking(o)
            // Closed workers are read again when the picker opens.
            if (o) agents.retry()
          }}
        >
          <PopoverAnchor asChild>
            <button type="button" className="ref-chip mt-1 flex-none rounded-sm px-1.5 py-0.5 text-xs" onClick={() => setPicking(p => !p)} data-recipient-chip={to ?? ''}>
              {to === null ? t('compose.toOwner', { role: who }) : `→ ${who}`}
            </button>
          </PopoverAnchor>
          <PopoverContent align="start" className="w-72 p-1" onCloseAutoFocus={e => (e.preventDefault(), box.current?.focus())}>
            <Picker
              place={place}
              owner={owner}
              agents={[...agents.byId.values()]}
              to={to}
              onPick={r => {
                setTo(r)
                setPicking(false)
              }}
            />
          </PopoverContent>
        </Popover>
        <textarea
          ref={box}
          rows={Math.min(8, Math.max(1, text.split('\n').length))}
          value={text}
          onChange={e => onChange(e.target.value, e.target.selectionStart)}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          aria-label={t('compose.box')}
          placeholder={t('compose.placeholder')}
          className="min-h-7 flex-1 resize-none bg-transparent py-1 text-sm outline-none"
          data-box=""
        />
        <button type="button" className="mt-1 flex-none text-ink-2 hover:text-ink" aria-label={t('compose.attach')} title={t('compose.attach')} onClick={() => fileInput.current?.click()}>
          <Paperclip className="size-4" aria-hidden />
        </button>
        <input
          ref={fileInput}
          type="file"
          multiple
          hidden
          onChange={e => {
            const picked = [...(e.target.files ?? [])]
            e.target.value = ''
            setFiles(f => [...f, ...picked])
          }}
          data-attach=""
        />
      </div>
      {files.length > 0 && <AttachedFiles files={files} remove={k => setFiles(f => f.filter((_, j) => j !== k))} />}
      <Under who={who} mentioned={mentioned.filter(m => `agent:${m.id}` !== to).map(m => m.name)} unresolved={unresolved} />
      {tried && stop !== null && (
        <p role="alert" className="mt-1 text-xs text-del" data-problem={stop.kind}>
          {stop.kind === 'noText' ? t('compose.noText') : stop.kind === 'tooMany' ? t('compose.tooMany', { most: stop.most }) : stop.kind === 'longName' ? t('compose.longName', { name: stop.name, most: stop.most }) : t('compose.tooLarge', { most: stop.most / 1024 / 1024 })}
        </p>
      )}
      {failed !== undefined && <RefusalLine error={failed} />}
    </div>
  )
}

/** The message drawn at once from the draft, "not delivered", until the written row replaces it. */
function drawn(place: Place, text: string, to: To, draft: string): Message {
  return {
    id: pendingId(draft),
    project: place.project,
    place: { channel: place.intent ? { kind: 'intent', id: place.intent } : { kind: 'project', id: place.project }, root: place.root ?? null },
    author: { kind: 'user' },
    kind: 'text',
    text,
    long: false,
    record: null,
    recipient: to,
    created_at: new Date().toISOString(),
    pos: 0,
    draft,
    attachments: [],
    delivery: { kind: 'message', agent: '', word: 'not_delivered', reason: null, beside: null, since: null, take_back: null },
  }
}

/** The recipients: the roles, then the intent's workers, each with its state; one that cannot take it greyed with why. */
function Picker({ place, owner, agents, to, onPick }: { place: Place; owner: Role; agents: Agent[]; to: To | null; onPick: (to: To | null) => void }) {
  const { t } = useChatText()
  const workers = place.intent === undefined ? [] : agents.filter(a => a.intent === place.intent && a.role === 'worker').sort((a, b) => a.name.localeCompare(b.name))
  const roles: Role[] = place.intent === undefined ? ['manager'] : ['manager', 'teamlead']
  const why = (a: Agent): string | null => {
    if (a.state === 'closed') return t('compose.closed')
    if (a.blind && a.blind !== place.task) return t('compose.notVisible')
    return null
  }
  const item = (key: string, picked: boolean, label: ReactNode, state: string | null, greyed: string | null, go: () => void) => (
    <button
      key={key}
      type="button"
      disabled={greyed !== null}
      onClick={go}
      className={cn('flex w-full items-baseline gap-2 rounded-sm px-2 py-1 text-left text-xs', picked ? 'bg-sunken' : 'hover:bg-sunken', greyed !== null && 'cursor-not-allowed opacity-50')}
      data-pick={key}
      title={greyed ?? undefined}
    >
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {(greyed ?? state) && <span className="flex-none text-ink-2">{greyed ?? state}</span>}
    </button>
  )
  return (
    <div role="menu" data-picker="">
      {item('', to === null, t('compose.toOwner', { role: t(`role.${owner}`) }), null, null, () => onPick(null))}
      {roles.map(r => item(r, to === r, t(`role.${r}`), null, null, () => onPick(r)))}
      {workers.map(a => item(`agent:${a.id}`, to === `agent:${a.id}`, <span className="font-mono">{a.name}</span>, t(`agent.${a.state}`), why(a), () => onPick(`agent:${a.id}`)))}
    </div>
  )
}

function AttachedFiles({ files, remove }: { files: File[]; remove: (k: number) => void }) {
  const { t, lang } = useChatText()
  return (
    <div className="mt-1 flex flex-wrap gap-1" data-attached="">
      {files.map((f, k) => (
        <span key={`${k}:${f.name}`} className="ctx">
          <ChipName name={f.name} />
          <span className="text-ink-2">{size(f.size, lang)}</span>
          <button type="button" aria-label={t('compose.unattach', { name: f.name })} onClick={() => remove(k)}>
            <X className="size-3" aria-hidden />
          </button>
        </span>
      ))}
    </div>
  )
}

/** The line under the box: who gets the message, who named in it does not, and names sent as written. */
function Under({ who, mentioned, unresolved }: { who: string; mentioned: string[]; unresolved: string[] }) {
  const { t } = useChatText()
  const names = [...new Set(mentioned)]
  return (
    <div className="mt-1 space-y-0.5 text-2xs text-ink-2" data-under="">
      <p>
        {t('compose.goesTo', { who })}
        {names.length > 0 && t('compose.mentioned', { names: names.join(', '), count: names.length })}
      </p>
      {unresolved.map(n => (
        <p key={n} data-unresolved={n}>
          {t(n.includes('#') ? 'compose.noTask' : 'compose.noIntent', { name: n })}
        </p>
      ))}
    </div>
  )
}
