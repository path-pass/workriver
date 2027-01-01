// "Go to" (⌘K, page.md 3.4): the projects and the intents by name and title; one pick goes
// there. Each opening is a view of its own (api/useLive): it reads when it opens and again on a
// notice or a reconnection while it is open, and an answer of an earlier opening is never shown.
import { useEffect, useRef, useState } from 'react'
import { visible } from '@/content/visible'
import { ofInputMethod } from '@/lib/keys'
import { Dialog, DialogContent, DialogTitle } from '@/ui/primitives/dialog'
import * as calls from '../api/calls'
import { together } from '../api/client'
import { going, type Life } from '../api/live'
import type { Intent, Project } from '../api/wire'
import { useLive } from '../api/useLive'
import { FailedRead } from './frames'
import { go } from './route'
import { useAppText } from './text'

interface Item {
  key: string
  name: string
  title: string
  go: () => void
}

async function items(life: Life): Promise<Item[]> {
  const projects: Project[] = (await calls.projects()).items
  going(life)
  const intents: Intent[][] = await together(projects.map(async p => (await calls.sidebar(p.id)).items))
  // absent-part: tasks by name in go to, `i14#5` (GET /api/names, R4/R7; A3b)
  return [
    ...projects.map(p => ({ key: p.id, name: '', title: p.title, go: () => go({ kind: 'project', project: p.id }) })),
    ...intents.flat().map(i => ({ key: i.id, name: `i${i.no}`, title: i.title, go: () => go({ kind: 'intent', project: i.project, intent: i.id }) })),
  ]
}

export function GoTo({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const { t } = useAppText()
  const [q, setQ] = useState('')
  const [at, setAt] = useState(0)
  // Each opening is a new view: a new key.
  const opening = useRef(0)
  const [key, setKey] = useState<string | null>(null)
  useEffect(() => {
    if (!open) return setKey(null)
    opening.current += 1
    setKey(`go-to:${opening.current}`)
    setQ('')
    setAt(0)
  }, [open])
  const live = useLive(key, ['projects', 'work'], items)
  const all = live.data ?? null
  const error = live.error ?? null
  const s = q.trim().toLowerCase()
  const shown = (all ?? []).filter(i => !s || i.name.toLowerCase().includes(s) || i.title.toLowerCase().includes(s)).slice(0, 50)
  const pick = (i: Item | undefined) => {
    if (!i) return
    onOpenChange(false)
    i.go()
  }
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent closeLabel={t('close')} className="top-[20%] max-w-lg translate-y-0 gap-0 p-0" showCloseButton={false}>
        <DialogTitle className="sr-only">{t('goTo')}</DialogTitle>
        <input
          autoFocus
          value={q}
          placeholder={t('goToPlaceholder')}
          aria-label={t('goTo')}
          onChange={e => {
            setQ(e.target.value)
            setAt(0)
          }}
          onKeyDown={e => {
            if (ofInputMethod(e.nativeEvent)) return
            if (e.key === 'ArrowDown') setAt(Math.min(at + 1, shown.length - 1))
            else if (e.key === 'ArrowUp') setAt(Math.max(at - 1, 0))
            else if (e.key === 'Enter') pick(shown[at])
            else return
            e.preventDefault()
          }}
          className="border-b border-line bg-transparent px-4 py-3 text-sm outline-none"
        />
        {error !== null ? (
          <FailedRead error={error} retry={live.retry} />
        ) : (
          <ul role="listbox" className="max-h-80 overflow-y-auto p-1">
            {shown.map((i, k) => (
              <li key={i.key} role="option" aria-selected={k === at}>
                <button type="button" className={`flex w-full items-center gap-2 rounded-sm px-3 py-1.5 text-left text-sm ${k === at ? 'bg-sunken' : ''}`} onMouseEnter={() => setAt(k)} onClick={() => pick(i)}>
                  {i.name && <span className="font-mono text-xs text-ink-2">{i.name}</span>}
                  <span className="truncate">{visible(i.title)}</span>
                </button>
              </li>
            ))}
            {all !== null && shown.length === 0 && <li className="px-3 py-2 text-sm text-ink-2">{t('nothingFound')}</li>}
          </ul>
        )}
      </DialogContent>
    </Dialog>
  )
}
