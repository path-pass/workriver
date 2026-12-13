// A project's to-dos: its roadmap (page.md 6.1, decisions 129 to 135). The open ones in rank
// order, whole (R21); add at the head, edit in place, order by drag or Alt+↑/↓, archive in the
// row's "⋯" (it asks nothing: nothing is lost), start on every row (W18, W18a); under the list,
// folded, the archived ones, newest first, each with "restore". Every write is one POST naming
// its to-do; its refusal shows in its row. The list is read again on a `projects` notice.
import { visible } from '@/content/visible'
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from 'react'
import { ChevronDown, ChevronRight, Ellipsis, GripVertical, Plus } from 'lucide-react'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/ui/primitives/popover'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { notRead } from '../api/client'
import type { Size, Todo } from '../api/wire'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { go } from '../app/route'
import { useAgents } from '../chat/agents'
import { Choice, Field } from './forms'
import { useProjectsText } from './text'
import { addedBy, moveTodo, stepTodo, type Move } from './roadmap'

export function Todos({ project }: { project: string }) {
  const { t } = useProjectsText()
  const live = useLive(`todos:${project}`, ['projects'], () => calls.todos(project))
  const agents = useAgents(project)
  const [adding, setAdding] = useState(false)
  const [dragging, setDragging] = useState<string | null>(null)
  const [over, setOver] = useState<string | null>(null)
  // W18 order: one move at a time for the list, until the order it made is shown (a move from
  // the order before would give the same rank again); its refusal, or a place no rank can give,
  // on the moved row.
  const ranking = useAct()
  const [moved, setMoved] = useState<Move | null>(null)
  // The row moved and its rank when the move was sent.
  const [made, setMade] = useState<{ id: string; before: number } | null>(null)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const list = live.data.items
  const title = (id: string) => visible(list.find(x => x.id === id)?.title ?? id)
  // The write answered and the list read still shows that row where it was (whoever moved it
  // since, the list then shows something newer; a to-do no longer listed waits for nothing).
  const unseen = made !== null && list.some(x => x.id === made.id && x.rank === made.before)
  // Seen once, the wait is over: the row moved back later by another stops nothing.
  if (made !== null && !unseen) setMade(null)
  const busy = ranking.busy || unseen
  const send = (m: Move | null) => {
    if (m === null || busy) return
    ranking.clear()
    setMoved(m)
    if (!('rank' in m)) return
    const before = list.find(x => x.id === m.id)!.rank
    void ranking.run(() => calls.rankTodo(m.id, { rank: m.rank })).then(done => {
      if (done !== null) setMade({ id: m.id, before })
    })
  }
  const note = (x: Todo) =>
    moved?.id !== x.id ? null : 'tied' in moved ? (
      <p role="alert" className="text-xs text-ink">
        {t('todos.tied', { title: visible(x.title), above: title(moved.tied.above), below: title(moved.tied.below) })}
      </p>
    ) : ranking.error !== null ? (
      <RefusalLine error={ranking.error} />
    ) : null
  return (
    <div className="min-h-0 flex-1 overflow-y-auto" data-todos="">
      <div className="mx-auto flex max-w-[860px] flex-col gap-2 px-5 py-4">
        <div className="flex items-baseline gap-2">
          <h2 className="text-sm font-[650]">{t('todos.roadmap')}</h2>
          <span className="text-xs text-ink-2">{t('todos.lead', { count: list.length })}</span>
          <Button size="xs" variant="outline" className="ml-auto" onClick={() => setAdding(true)} data-add-todo="">
            <Plus aria-hidden size={12} />
            {t('todos.add')}
          </Button>
        </div>
        {adding && <TodoForm project={project} onDone={() => setAdding(false)} />}
        {list.length === 0 ? (
          <p className="py-3 text-sm text-ink-2">{t('todos.none')}</p>
        ) : (
          <ol className="flex flex-col" data-open-todos="">
            {list.map(x => (
              <li
                key={x.id}
                data-todo={x.id}
                draggable={!busy}
                onDragStart={e => {
                  e.dataTransfer.effectAllowed = 'move'
                  e.dataTransfer.setData('text/plain', x.id)
                  setDragging(x.id)
                }}
                onDragEnd={() => {
                  setDragging(null)
                  setOver(null)
                }}
                onDragOver={e => {
                  if (dragging === null) return
                  e.preventDefault()
                  setOver(x.id)
                }}
                onDrop={e => {
                  e.preventDefault()
                  if (dragging !== null) send(moveTodo(list, dragging, x.id))
                  setDragging(null)
                  setOver(null)
                }}
                onKeyDown={e => {
                  if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return
                  e.preventDefault()
                  send(stepTodo(list, x.id, e.key === 'ArrowUp' ? -1 : 1))
                }}
                className={cn('border-b border-line', over === x.id && dragging !== x.id && 'shadow-[inset_0_2px_0_var(--ink-2)]')}
              >
                <TodoRow todo={x} by={addedBy(x, agents.byId)} note={note(x)} />
              </li>
            ))}
          </ol>
        )}
        {/* The end of the list as a place to drop: a to-do moved to the end. */}
        {dragging !== null && (
          <div
            className={cn('h-6', over === '' && 'shadow-[inset_0_2px_0_var(--ink-2)]')}
            data-todos-end=""
            onDragOver={e => {
              e.preventDefault()
              setOver('')
            }}
            onDrop={e => {
              e.preventDefault()
              send(moveTodo(list, dragging, null))
              setDragging(null)
              setOver(null)
            }}
          />
        )}
        {/* The open list's addition: always there for it. */}
        <Archived project={project} count={live.data.archived ?? 0} />
      </div>
    </div>
  )
}

/** One open to-do: its handle, title, size, text folded to two lines, who added it and when; start, and "⋯" with edit and archive. */
function TodoRow({ todo, by, note }: { todo: Todo; by: ReturnType<typeof addedBy>; note: React.ReactNode }) {
  const { t, date } = useProjectsText()
  const [editing, setEditing] = useState(false)
  const [menu, setMenu] = useState(false)
  // Start and archive are one row's writes, one at a time; the refusal shows in the row.
  const w = useAct()
  if (editing) return <TodoForm project={todo.project} todo={todo} onDone={() => setEditing(false)} />
  return (
    <div className="flex items-start gap-2 py-2.5">
      <button type="button" aria-label={t('todos.move', { title: visible(todo.title) })} title={t('todos.moveHint')} className="mt-0.5 flex-none cursor-grab text-ink-2 hover:text-ink">
        <GripVertical aria-hidden size={14} />
      </button>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex min-w-0 items-baseline gap-1.5">
          <b className="min-w-0 truncate text-sm font-[600]" lang={contentLang(todo.title)}>
            {visible(todo.title)}
          </b>
          {todo.size && (
            <span className="flex-none font-mono text-[10px] text-ink-2" data-size={todo.size}>
              {todo.size}
            </span>
          )}
        </div>
        {todo.text && <Folded text={todo.text} />}
        <span className="text-xs text-ink-2" data-added-by="">
          {t('todos.added', { who: by.you ? t('todos.you') : visible(by.name), when: date(todo.created_at, false) })}
        </span>
        {note}
        {w.error !== null && <RefusalLine error={w.error} />}
      </div>
      <Button
        size="xs"
        variant="ghost"
        className="flex-none text-ink-2"
        disabled={w.busy}
        data-start=""
        onClick={() =>
          void w.run(async () => {
            const r = await calls.startTodo(todo.id)
            // The user's own start picks the new draft (the user, 2026-12-02).
            const intent = notRead(r) ? (typeof r.written.intent === 'string' ? r.written.intent : null) : (r.intent?.id ?? null)
            if (intent) go({ kind: 'intent', project: todo.project, intent })
          })
        }
      >
        {t('todos.start')}
      </Button>
      <Popover open={menu} onOpenChange={setMenu}>
        <PopoverTrigger asChild>
          <button type="button" aria-label={t('todos.menu', { title: visible(todo.title) })} className="flex h-6 w-6 flex-none items-center justify-center rounded-[5px] text-ink-2 hover:bg-sunken hover:text-ink">
            <Ellipsis aria-hidden size={14} />
          </button>
        </PopoverTrigger>
        <PopoverContent align="end" className="flex w-40 flex-col p-1">
          <button
            type="button"
            className="rounded-sm px-2 py-1.5 text-left text-sm hover:bg-sunken"
            onClick={() => {
              setMenu(false)
              setEditing(true)
            }}
          >
            {t('todos.edit')}
          </button>
          <button
            type="button"
            disabled={w.busy}
            className="rounded-sm px-2 py-1.5 text-left text-sm hover:bg-sunken disabled:opacity-50"
            onClick={() => {
              setMenu(false)
              void w.run(() => calls.archiveTodo(todo.id))
            }}
          >
            {t('todos.archive')}
          </button>
        </PopoverContent>
      </Popover>
    </div>
  )
}

/** A to-do's text folded to two lines, with "more" when it is longer; "less" folds it again. */
function Folded({ text }: { text: string }) {
  const { t } = useProjectsText()
  const ref = useRef<HTMLParagraphElement>(null)
  const [open, setOpen] = useState(false)
  const [long, setLong] = useState(false)
  useLayoutEffect(() => {
    const p = ref.current
    if (p && !open) setLong(p.scrollHeight > p.clientHeight + 1)
  }, [text, open])
  return (
    <div className="flex flex-col items-start">
      <p ref={ref} className={cn('text-sm whitespace-pre-wrap text-ink-2', !open && 'line-clamp-2')} lang={contentLang(text)}>
        {visible(text)}
      </p>
      {(long || open) && (
        <button type="button" className="text-xs text-you-ink underline underline-offset-2" aria-expanded={open} onClick={() => setOpen(o => !o)}>
          {open ? t('todos.less') : t('todos.more')}
        </button>
      )}
    </div>
  )
}

const SIZES = ['S', 'M', 'L'] as const
type SizeChoice = Size | 'none'

/** Add a to-do (W18 `todo add`), or edit one in place (`todo edit`): title, text, size. */
function TodoForm({ project, todo, onDone }: { project: string; todo?: Todo; onDone: () => void }) {
  const { t } = useProjectsText()
  const act = useAct()
  const [title, setTitle] = useState(todo?.title ?? '')
  const [text, setText] = useState(todo?.text ?? '')
  const [size, setSize] = useState<SizeChoice>(todo?.size ?? 'none')
  const first = useRef<HTMLDivElement>(null)
  useEffect(() => first.current?.querySelector<HTMLElement>('input')?.focus(), [])
  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (!title.trim()) return
    const s = size === 'none' ? null : size
    const ok = await act.run(() => (todo ? calls.editTodo(todo.id, { title: title.trim(), text, size: s }) : calls.addTodo(project, { title: title.trim(), text, size: s })))
    if (ok) onDone()
  }
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 rounded-md border border-line bg-surface p-3" data-todo-form={todo ? 'edit' : 'add'}>
      <div ref={first}>
        <Field label={t('todos.title')} value={title} onChange={setTitle} required />
      </div>
      <Field label={t('todos.text')} value={text} onChange={setText} lines={3} />
      <Choice<SizeChoice> label={t('todos.size')} value={size} onChange={setSize} options={[...SIZES.map(s => ({ value: s, label: s })), { value: 'none' as const, label: t('todos.noSize') }]} />
      {act.error !== null && <RefusalLine error={act.error} />}
      <div className="flex justify-end gap-2">
        <Button type="button" size="sm" variant="ghost" onClick={onDone}>
          {t('form.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={act.busy || !title.trim()}>
          {todo ? t('todos.save') : t('todos.addSubmit')}
        </Button>
      </div>
    </form>
  )
}

/** The archived to-dos, folded under the list (decision 135): read when opened, newest first, whole; each "restore". */
function Archived({ project, count }: { project: string; count: number }) {
  const { t } = useProjectsText()
  const [open, setOpen] = useState(false)
  return (
    <div className="mt-2 flex flex-col" data-archived="">
      <button type="button" className="flex items-center gap-1 py-1 text-left text-xs text-ink-2 hover:text-ink" aria-expanded={open} onClick={() => setOpen(o => !o)}>
        {open ? <ChevronDown aria-hidden size={12} /> : <ChevronRight aria-hidden size={12} />}
        {t('todos.archived', { count })}
      </button>
      {open && <ArchivedList project={project} />}
    </div>
  )
}

function ArchivedList({ project }: { project: string }) {
  const { t, date } = useProjectsText()
  const live = useLive(`todos-archived:${project}`, ['projects'], () => calls.archivedTodos(project))
  const agents = useAgents(project)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder rows={2} />
  if (live.data.length === 0) return <p className="py-2 text-xs text-ink-2">{t('todos.noneArchived')}</p>
  return (
    <ol className="flex flex-col" data-archived-todos="">
      {live.data.map(x => {
        const by = addedBy(x, agents.byId)
        return (
          <li key={x.id} data-todo={x.id} className="border-b border-line">
            <ArchivedRow todo={x} who={by.you ? t('todos.you') : visible(by.name)} when={date(x.updated_at, false)} />
          </li>
        )
      })}
    </ol>
  )
}

function ArchivedRow({ todo, who, when }: { todo: Todo; who: string; when: string }) {
  const { t } = useProjectsText()
  const w = useAct()
  return (
    <div className="flex items-start gap-2 py-2 text-ink-2">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <div className="flex min-w-0 items-baseline gap-1.5">
          <span className="min-w-0 truncate text-sm" lang={contentLang(todo.title)}>
            {visible(todo.title)}
          </span>
          {todo.size && <span className="flex-none font-mono text-[10px]">{todo.size}</span>}
        </div>
        {todo.text && (
          <p className="text-xs whitespace-pre-wrap" lang={contentLang(todo.text)}>
            {visible(todo.text)}
          </p>
        )}
        <span className="text-xs">{t('todos.archivedBy', { who, when })}</span>
        {w.error !== null && <RefusalLine error={w.error} />}
      </div>
      <Button size="xs" variant="outline" className="flex-none" disabled={w.busy} data-restore="" onClick={() => void w.run(() => calls.restoreTodo(todo.id))}>
        {t('todos.restore')}
      </Button>
    </div>
  )
}
