// The input box (page.md 7.1, 3.4 (b)): Markdown; Cmd+Enter or Ctrl+Enter sends, Enter is a new
// line; "attach" (W32). What it is for stands over the field, and in a thread in it, with who gets
// it; the button has the word. The recipient is chosen in one place, the chip beside it: a click,
// or "@" typed as the box's first thing, opens the picker (the manager, the teamlead, the
// intent's workers, each with its state; one at most; one that cannot take it greyed with why).
// An agent named in the text is a reference only, and a line under the box says that it does not get
// the message. "#" opens the completion (the open intent's tasks, then the project's intents). A name
// typed is looked up as the user types, for the line under the box; one that resolves to nothing
// is sent as written, and the line says so. The draft is kept per place across a reload, its files as
// long as the page is there (outbox.ts). Sending
// hands the text over and the box is empty at once: the message is drawn at once, and the names
// in it are resolved when it is sent (outbox.ts, compose.ts `made`).
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ClipboardEvent, type KeyboardEvent, type ReactNode } from 'react'
import { Paperclip, X } from 'lucide-react'
import { proseSpans } from '@/content/proseSpans'
import { visible } from '@/content/visible'
import { ChipName } from '@/content/Chips'
import { cn } from '@/lib/utils'
import { ofInputMethod, sendKeys } from '@/lib/keys'
import { recall, remember } from '@/lib/storage'
import { Button } from '@/ui/primitives/button'
import { Popover, PopoverAnchor, PopoverContent } from '@/ui/primitives/popover'
import * as calls from '../api/calls'
import { Stopped, type Reader } from '../api/live'
import type { Agent, Resolution } from '../api/wire'
import { useLiveContext } from '../api/useLive'
import { RefusalLine } from '../app/frames'
import { size } from '../attachments/Files'
import type { Agents } from './agents'
import type { ChannelOf } from './Channel'
import { made, namedAgents, problem, typedNames } from './compose'
import { RowContext } from './Message'
import { drawn, useOutboxes, type Outbox } from './outbox'
import { useChatText } from './text'
import { TooMuch } from './TooMuch'
import { appended, OpenBoxContext } from './openBox'

/** Where the box writes: its place, the name of its intent (`i14`), the task whose thread it is. */
export interface Place extends ChannelOf {
  intentNo?: string
  task?: string
}

/** What a message is there: the first of a new thread; or, to who gets it, what it is in the one that is open. */
export type Kind = 'topic' | 'ask' | 'reply' | 'write'

type Role = 'manager' | 'teamlead'
/** A recipient: a role, or an agent by id. */
type To = Role | `agent:${string}`

/** The completion's lists, each once its read answered. */
interface Lists {
  tasks?: Option[]
  intents?: Option[]
}

/** What the line under the box says of the names in the text. */
interface Seen {
  /** The agents named, by name. */
  mentioned: { id: string; name: string }[]
  /** The names typed, as written. */
  typed: string[]
}

const NONE: Seen = { mentioned: [], typed: [] }

/** One entry of the "#" completion. */
interface Option {
  name: string
  title: string
}

const draftKey = (p: Place) => `wr.next.draft:${p.intent ? `intent:${p.intent}` : `project:${p.project}`}:${p.root ?? ''}`

function readDraft(key: string): { text: string; to: To | null } {
  try {
    const d = JSON.parse(recall(key) ?? 'null') as { text?: unknown; to?: unknown } | null
    return { text: typeof d?.text === 'string' ? d.text : '', to: typeof d?.to === 'string' ? (d.to as To) : null }
  } catch {
    return { text: '', to: null }
  }
}

/**
 * `about`: what its place is called, over the field. `talk`: it is the box of a page of one thing
 * (answer/Talk.tsx), what that is `of`, and the agent that asked: it has a draft of its own beside
 * the conversation's, goes to who asked until the user picks another, and is one line until the
 * keyboard, words or files are in it.
 */
export function Composer({ place, agents, outbox, kind, about, talk }: { place: Place; agents: Agents; outbox: Outbox; kind: Kind; about?: ReactNode; talk?: { of: string; asker?: string } }) {
  const { t } = useChatText()
  const live = useLiveContext()
  const owner: Role = place.intent ? 'teamlead' : 'manager'
  const key = talk ? `wr.next.draft:talk:${talk.of}` : draftKey(place)
  const first = useMemo(() => readDraft(key), [key])
  const [text, setText] = useState(first.text)
  const [chosen, setTo] = useState<To | null>(first.to)
  const to = chosen ?? (talk?.asker === undefined ? null : `agent:${talk.asker}` as const)
  const outboxes = useOutboxes()
  const files = useSyncExternalStore(outboxes.subscribe, () => outboxes.files(key))
  const setFiles = (to: readonly File[]) => outboxes.attach(key, to)
  const [inside, setInside] = useState(false)
  const [picking, setPicking] = useState(false)
  const [resolved, setResolved] = useState<ReadonlyMap<string, Resolution>>(new Map())
  const [failed, setFailed] = useState<unknown>(undefined)
  const [tried, setTried] = useState(false)
  const [hash, setHash] = useState<{ at: number; query: string; on: number } | null>(null)
  const [seen, setSeen] = useState<Seen>(NONE)
  const box = useRef<HTMLTextAreaElement>(null)
  // WebKit lays out the deletion before inserting the replacement. A shorter
  // box then clamps the list's scrollTop and looks like the reader scrolled up.
  useLayoutEffect(() => {
    const el = box.current!
    let frame: number | undefined
    function release() {
      if (frame === undefined) return
      cancelAnimationFrame(frame)
      frame = undefined
      el.style.minHeight = ''
    }
    function hold() {
      if (frame !== undefined) return
      el.style.minHeight = `${el.offsetHeight}px`
      // An interrupted edit (including composition) may never send input.
      frame = requestAnimationFrame(release)
    }
    function onInput(event: Event) {
      // WebKit deletes marked text in a separate edit before committing it.
      if (event instanceof InputEvent && event.inputType === 'deleteCompositionText') return
      release()
    }
    el.addEventListener('beforeinput', hold)
    el.addEventListener('input', onInput)
    return () => {
      el.removeEventListener('beforeinput', hold)
      el.removeEventListener('input', onInput)
      release()
    }
  }, [])

  // Follow only the last new channel post from this box. Starting another draft cancels
  // the jump, and leaving the conversation unmounts the box that would have opened it.
  const { openThread } = useContext(RowContext)
  const openBox = useContext(OpenBoxContext)
  const follow = useRef<string | null>(null)
  const [written, setWritten] = useState<{ draft: string; id: string }>()
  useLayoutEffect(() => {
    if (text || files.length || picking) follow.current = null
    if (written && written.draft === follow.current) {
      follow.current = null
      openBox.goesOn = document.activeElement === box.current ? written.id : null
      openThread?.(written.id)
    }
  }, [text, files, picking, written, openThread, openBox])
  // The user was in the channel's box when this thread opened: they go on typing here. Before
  // the browser takes the next key, so none falls between the two boxes.
  useLayoutEffect(() => {
    if (place.root !== undefined && openBox.goesOn === place.root) {
      box.current!.focus()
      box.current!.setSelectionRange(box.current!.value.length, box.current!.value.length)
    }
    openBox.goesOn = null
  }, [openBox, place.root])
  const fileInput = useRef<HTMLInputElement>(null)
  // Where a pick puts the caret: set in the same commit as the pick's text, before the browser
  // takes the next key, so a letter typed at once lands after the name.
  const caretAt = useRef<number | null>(null)
  useLayoutEffect(() => {
    const at = caretAt.current
    if (at === null) return
    caretAt.current = null
    box.current?.setSelectionRange(at, at)
  })

  useEffect(() => remember(key, JSON.stringify(text === '' && chosen === null ? null : { text, to: chosen })), [key, text, chosen])

  // This box is the open one while it is drawn: what another part adds (the code view's
  // picked lines, 5.2) goes after its text, and the box takes the focus, its caret at the end.
  useEffect(
    () =>
      openBox.open(added => {
        setText(now => appended(now, added))
        requestAnimationFrame(() => {
          const el = box.current
          if (!el) return
          el.focus()
          el.setSelectionRange(el.value.length, el.value.length)
        })
      }),
    [openBox],
  )

  // The project's agents by name, for the names in the text (an agent named is a reference);
  // undefined until read: the post reads them then (compose.ts `made`).
  const named = useMemo(() => agents.byId && [...agents.byId.values()].filter(a => a.project === place.project), [agents.byId, place.project])
  // A fresh list can arrive faster than the lookup delay. Only the ids and names affect a mention.
  const namesKey = useMemo(() => JSON.stringify(named?.map(a => [a.id, a.name])), [named])

  // The names in the text's prose, for the line under the box, as the user types: the agents
  // named, and the names typed, looked up (one read for those not looked up yet). A failed
  // lookup says nothing here: the post looks them up again when it is sent.
  useEffect(() => {
    if (text === '') {
      if (seen !== NONE) setSeen(NONE)
      return
    }
    let gone = false
    const timer = setTimeout(() => {
      const prose = proseSpans(text)
      const now: Seen = { mentioned: named === undefined ? [] : namedAgents(text, prose, named), typed: [...new Set(typedNames(text, prose).map(f => f.written))] }
      setSeen(now)
      const missing = now.typed.filter(n => !resolved.has(n))
      if (missing.length > 0) calls.names(place.project, missing).then(got => !gone && setResolved(r => new Map([...r, ...got.map(g => [g.name, g] as const)])), () => {})
    }, 250)
    return () => {
      gone = true
      clearTimeout(timer)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- namesKey covers named, resolved is a cache, seen is only reset on empty
  }, [text, namesKey, place.project])

  const recipient = to === null ? undefined : to.startsWith('agent:') ? agents.byId?.get(to.slice(6)) : undefined
  // Who gets it: the role or the agent picked, or the channel's owner.
  const who = to === null ? t(`role.${owner}`) : to === 'manager' || to === 'teamlead' ? t(`role.${to}`) : (recipient ? visible(recipient.name) : to.slice(6, 14))
  const stop = problem(text, files)

  /** Hands the text over to the outbox, which makes and sends its post; the box is empty at once. */
  function send() {
    setTried(true)
    if (stop !== null) return
    setFailed(undefined)
    const draft = crypto.randomUUID()
    const conversation: calls.Conversation = { channel: place.intent ? 'intent' : 'project', id: place.intent ?? place.project, root: place.root }
    const handed = { to: conversation, recipient: to ?? undefined, text, draft, files: [...files], project: place.project, agents: named, known: resolved }
    const outgoing = { draft, message: drawn(place, text, to ?? owner, draft), post: () => made(handed) }
    follow.current = place.root ? null : draft
    outbox.add(outgoing, id => setWritten({ draft, id }))
    setText('')
    // Clear in this commit so the empty-text effect needs no second render after send.
    setSeen(NONE)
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

  // The completion's two lists, the open intent's tasks (a quick read) and the project's intents
  // (on `year`, hundreds of ms), each a view of the page's reader (live.ts: never two reads of a
  // view at once): opened at the first "#", read again at each opening, closed with the box. What
  // a list last read is drawn until its read answers, each as soon as it comes.
  const [lists, setLists] = useState<Lists>({})
  const views = useRef<Reader[] | null>(null)
  useEffect(
    () => () => {
      for (const r of views.current ?? []) live.closeView(r)
    },
    [live],
  )
  function view(read: () => Promise<Lists>): Reader {
    return live.open({
      kinds: [],
      read: async () => {
        try {
          const got = await read()
          setLists(l => ({ ...l, ...got }))
        } catch (e) {
          if (e instanceof Stopped) throw e
          setFailed(e)
          close()
        }
      },
    })
  }
  function opening() {
    if (views.current !== null) {
      for (const r of views.current) r.poke()
      return
    }
    views.current = [
      view(async () => ({ tasks: place.intent ? (await calls.tasks(place.intent)).map(x => ({ name: `${place.intentNo}#${x.no}`, title: x.title })) : [] })),
      view(async () => ({ intents: (await calls.sidebar(place.project)).items.map(i => ({ name: `i${i.no}`, title: i.title })) })),
    ]
  }
  function complete(at: number, query: string) {
    if (hash === null) opening()
    setHash(h => ({ at, query, on: h?.at === at ? h.on : 0 }))
  }
  const options = useMemo(() => {
    if (hash === null) return []
    const q = hash.query.toLowerCase()
    return [...(lists.tasks ?? []), ...(lists.intents ?? [])].filter(o => q === '' || o.name.toLowerCase().includes(q) || o.title.toLowerCase().includes(q)).slice(0, 20)
  }, [hash, lists])
  const on = hash === null ? 0 : Math.min(hash.on, Math.max(options.length - 1, 0))

  function close() {
    setHash(null)
  }

  function pick(o: Option) {
    if (hash === null) return
    const end = hash.at + 1 + hash.query.length
    const value = `${text.slice(0, hash.at)}${o.name} ${text.slice(end)}`
    setText(value)
    close()
    caretAt.current = hash.at + o.name.length + 1
  }

  function onKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (ofInputMethod(e.nativeEvent)) return
    const bare = !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey
    if (hash !== null && options.length > 0) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        const n = options.length
        setHash({ ...hash, on: (on + (e.key === 'ArrowDown' ? 1 : n - 1)) % n })
        return
      }
      if ((e.key === 'Enter' || e.key === 'Tab') && bare) {
        e.preventDefault()
        pick(options[on]!)
        return
      }
    }
    if (e.key === 'Escape' && hash !== null) {
      e.preventDefault()
      close()
      return
    }
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault()
      send()
    }
  }

  function onPaste(e: ClipboardEvent<HTMLTextAreaElement>) {
    const pasted = [...e.clipboardData.files]
    if (pasted.length === 0) return
    e.preventDefault()
    setFiles([...files, ...pasted])
  }

  const shown = text === '' ? NONE : seen
  const unresolved = shown.typed.filter(n => resolved.get(n)?.kind === 'not_here')
  const line = kind === 'topic' ? t('compose.topic') : t(`compose.${kind}.to`, { name: who })
  const folded = talk !== undefined && !inside && !picking && text === '' && files.length === 0
  return (
    <div
      className={cn('relative flex-none', !talk && 'border-t border-line px-3 py-2')} data-composer=""
      onFocus={() => setInside(true)} onBlur={e => !e.currentTarget.contains(e.relatedTarget) && setInside(false)}
    >
      {hash !== null && options.length > 0 && (
        <ul role="listbox" className="absolute bottom-full left-3 right-3 mb-1 max-h-60 overflow-auto rounded-md border border-line bg-canvas py-1 text-xs shadow-md" data-completion="">
          {options.map((o, k) => (
            <li
              key={o.name}
              role="option"
              aria-selected={k === on}
              className={cn('cursor-pointer px-2 py-1', k === on && 'bg-sunken')}
              onMouseDown={e => {
                e.preventDefault()
                pick(o)
              }}
            >
              <span className="font-mono">{o.name}</span> <span className="text-ink-2">{visible(o.title)}</span>
            </li>
          ))}
        </ul>
      )}
      {(about !== undefined || kind === 'topic') && (
        <div className="mb-1.5 text-sm" data-about="">
          {about !== undefined && <p className="truncate text-xs text-ink-2">{about}</p>}
          {kind === 'topic' && <p className="font-[650]">{line}</p>}
        </div>
      )}
      {/* Keep the empty box one row high even with a long placeholder. Older
          engines use rows for explicit breaks and scroll wrapped lines. */}
      <textarea
        ref={box}
        rows={Math.min(8, text.split('\n').length)}
        value={text}
        onChange={e => onChange(e.target.value, e.target.selectionStart)}
        onKeyDown={onKeyDown}
        onPaste={onPaste}
        aria-label={line}
        placeholder={kind === 'topic' ? undefined : line}
        className="field block max-h-[calc(8lh+14px)] w-full field-sizing-content resize-none text-sm placeholder:truncate placeholder-shown:field-sizing-fixed"
        data-box=""
      />
      {files.length > 0 && <AttachedFiles files={files} remove={k => setFiles(files.filter((_, j) => j !== k))} />}
      {/* The keyboard stays in the field: WebKit would take it from there, and the line fold under the press. */}
      <div className={cn('mt-2.5 flex items-center gap-2', folded && 'hidden')} data-foot-line="" onMouseDown={e => e.preventDefault()}>
        <button type="button" className="flex-none text-ink-2 hover:text-ink" aria-label={t('compose.attach')} title={t('compose.attach')} onClick={() => fileInput.current?.click()}>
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
            setFiles([...files, ...picked])
          }}
          data-attach=""
        />
        <Popover
          open={picking}
          onOpenChange={o => {
            setPicking(o)
            // Closed workers are read again when the picker opens.
            if (o) agents.retry()
          }}
        >
          <PopoverAnchor asChild>
            <button type="button" className="ref-chip ml-auto min-w-0 truncate rounded-sm px-1.5 py-0.5 text-xs" onClick={() => setPicking(p => !p)} data-recipient-chip={to ?? ''}>
              {to === null ? t('compose.toOwner', { role: who }) : `→ ${who}`}
            </button>
          </PopoverAnchor>
          <PopoverContent align="end" className="w-72 p-1" onCloseAutoFocus={e => (e.preventDefault(), box.current?.focus())}>
            <Picker
              place={place}
              owner={owner}
              agents={agents.byId === undefined ? [] : [...agents.byId.values()]}
              to={to}
              onPick={r => {
                // Of who asked, the owner is another.
                setTo(r ?? (talk?.asker === undefined ? null : owner))
                setPicking(false)
              }}
            />
          </PopoverContent>
        </Popover>
        <Button
          type="button" variant="outline" size="sm" className="flex-none rounded-sm" data-send=""
          onClick={() => {
            send()
            box.current!.focus()
          }}
        >
          {t(kind === 'topic' ? 'compose.send' : `compose.${kind}.act`)}<kbd className="font-sans font-normal opacity-80" aria-hidden>{sendKeys()}</kbd>
        </Button>
      </div>
      <Under mentioned={shown.mentioned.filter(m => `agent:${m.id}` !== to).map(m => m.name)} unresolved={unresolved} />
      {tried && stop !== null && (stop.kind === 'noText' ? <p role="alert" className="mt-1 text-xs text-del" data-problem={stop.kind}>{t('compose.noText')}</p> : <TooMuch over={stop} />)}
      {failed !== undefined && <RefusalLine error={failed} />}
    </div>
  )
}

/** The recipients: the roles, then the intent's workers, each with its state; one that cannot take it greyed with why. */
function Picker({ place, owner, agents, to, onPick }: { place: Place; owner: Role; agents: Agent[]; to: To | null; onPick: (to: To | null) => void }) {
  const { t } = useChatText()
  const workers = place.intent === undefined ? [] : agents.filter(a => a.intent === place.intent && a.role === 'worker').sort((a, b) => a.name.localeCompare(b.name))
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
      {item('', to === null || to === owner, t('compose.toOwner', { role: t(`role.${owner}`) }), null, null, () => onPick(null))}
      {owner === 'teamlead' && item('manager', to === 'manager', t('role.manager'), null, null, () => onPick('manager'))}
      {workers.map(a => item(`agent:${a.id}`, to === `agent:${a.id}`, <span className="font-mono">{visible(a.name)}</span>, t(`agent.${a.state}`), why(a), () => onPick(`agent:${a.id}`)))}
    </div>
  )
}

function AttachedFiles({ files, remove }: { files: readonly File[]; remove: (k: number) => void }) {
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

/** Under the box: who named in the text does not get it, and names sent as written. */
function Under({ mentioned, unresolved }: { mentioned: string[]; unresolved: string[] }) {
  const { t } = useChatText()
  const names = [...new Set(mentioned)]
  return (names.length > 0 || unresolved.length > 0) && (
    <div className="mt-1 space-y-0.5 text-2xs text-ink-2" data-under="">
      {names.length > 0 && <p>{t('compose.mentioned', { names: names.map(visible).join(', '), count: names.length })}</p>}
      {unresolved.map(n => (
        <p key={n} data-unresolved={n}>
          {t(n.includes('#') ? 'compose.noTask' : 'compose.noIntent', { name: n })}
        </p>
      ))}
    </div>
  )
}
