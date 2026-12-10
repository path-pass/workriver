// The middle's "code" of an intent (page.md 5.2): a line picker and a commit picker at the
// top, the tree of changed files on the left, the diff beside it. The lines are the intent
// read's (the middle's one read, handed down as to the flow and the agents); a line's code is
// read when it is shown and on "read again" alone (reading.ts), never on a notice. The line and
// the commit picked are the view's, not the address's (3.3 names neither).
//
// The diff shows every file in one list, or one file alone: a file picked in the tree is shown
// alone, with its head held above it, "previous file / next file" (J / K, 13's keys of a list)
// and "all files", which gives the list back at that file. The list is shown first (a small
// change is read fastest that way); the last choice is kept for the session, in memory only.
import { useEffect, useRef, useState } from 'react'
import { ChevronLeft, ChevronRight, PanelLeft } from 'lucide-react'
import type { VirtuosoHandle } from 'react-virtuoso'
import { cn } from '@/lib/utils'
import { recall, remember } from '@/lib/storage'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import * as calls from '../api/calls'
import type { IntentParts, Line, LineCommit, LineDiff } from '../api/types'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { FailedRead, Placeholder } from '../app/frames'
import { plainKey } from '../lib/keys'
import { DiffList, FileHead } from './DiffList'
import { useExpand } from './expand'
import { useReading } from './reading'
import { useCodeText } from './text'
import { FileTree } from './FileTree'

type IntentAddress = Extract<Address, { kind: 'intent' }>

const TREE = 'workriver.next.code.tree'
/** One file alone was the last choice: kept while the page lives, never stored. */
let aloneLast = false
const SELECT = 'h-7 max-w-[22rem] min-w-0 truncate rounded-sm border border-line bg-surface px-1.5 text-xs text-ink'

/** The lines that produce code: those that name a repository and a branch, in the line key's order. */
export const codeLines = (parts: IntentParts) => (parts.lines ?? []).filter(l => l.repository !== null && l.branch !== null)

export function CodeView({ address, parts }: { address: IntentAddress; parts: IntentParts }) {
  const { t } = useCodeText()
  const lines = codeLines(parts)
  // The repositories' names, for the picker: the project's record, no git (as the flow's line key reads them).
  const repos = useLive(`code-repositories:${address.project}`, ['projects'], () => calls.project(address.project).then(r => r.repositories ?? []))
  const [picked, setPicked] = useState<string | undefined>(undefined)
  if (lines.length === 0) return <p className="px-6 py-8 text-sm text-ink-2" data-no-code="">{t('noCode')}</p>
  // The line picked, or the first open one, or the first.
  const line = lines.find(l => l.id === picked) ?? lines.find(l => l.state === 'open') ?? lines[0]!
  const names = new Map((repos.data ?? []).map(r => [r.id, r.name]))
  return <LineCode key={line.id} line={line} lines={lines} names={names} pick={setPicked} />
}

function LineCode({ line, lines, names, pick }: { line: Line; lines: Line[]; names: Map<string, string>; pick: (id: string) => void }) {
  const { t, when, date } = useCodeText()
  const [commit, setCommit] = useState<string | undefined>(undefined)
  const [asked, setAsked] = useState(0)
  const state = useReading(line.id, commit, asked)
  const r = state.reading
  const code = useExpand(line.id, commit, r)
  // The line's commits as last listed: kept while another reading of the line is on its way.
  const [commits, setCommits] = useState<{ items: LineCommit[]; more: boolean } | null>(null)
  useEffect(() => {
    if (r?.first.commits) setCommits({ items: r.first.commits, more: r.first.more_commits ?? false })
  }, [r?.first])
  const [treeShown, setTreeShown] = useState(() => recall(TREE) !== 'hidden')
  const [file, setFile] = useState<string | null>(null)
  const [wanted, setWanted] = useState<number | null>(null)
  const list = useRef<VirtuosoHandle>(null)
  // The file shown alone, of this reading; a new reading starts as the last choice was.
  const [mode, setMode] = useState<{ of?: LineDiff; file: number | null }>({ file: null })
  const alone = !r ? null : mode.of === r.first ? mode.file : aloneLast ? 0 : null
  const toAlone = (f: number | null) => {
    aloneLast = f !== null
    setMode({ of: r!.first, file: f })
    if (f !== null) setFile(r!.first.paths![f]!.path)
  }
  const count = r?.first.paths?.length ?? 0

  // A file not read yet is read up to, a page at a time; then, in the list, the diff is put at it.
  useEffect(() => {
    const want = wanted ?? alone
    if (want === null || !r) return
    if (want < r.files.length) {
      if (wanted !== null && alone === null) list.current?.scrollToIndex({ index: code.heads[wanted]!, align: 'start' })
      setWanted(null)
    } else if (!state.paging && state.moreError === undefined && r.next) state.more()
  }, [wanted, alone, r, state, code.heads])

  // J / K: the next and the previous file, while one is shown alone.
  useEffect(() => {
    if (alone === null) return
    const key = (e: KeyboardEvent) => {
      if (!plainKey(e)) return
      const by = e.key.toLowerCase() === 'j' ? 1 : e.key.toLowerCase() === 'k' ? -1 : 0
      if (by === 0 || alone + by < 0 || alone + by >= count) return
      e.preventDefault()
      toAlone(alone + by)
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })

  const toTree = (shown: boolean) => {
    setTreeShown(shown)
    remember(TREE, shown ? 'shown' : 'hidden')
  }
  const lineName = (l: Line) => {
    const words = [l.branch!, names.get(l.repository!)].filter(Boolean).join(' · ')
    return l.state === 'open' ? words : `${words} (${t(`lineState.${l.state}`)})`
  }
  const paths = r?.first.paths ?? []
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-code={line.id}>
      <div className="flex flex-none flex-wrap items-center gap-2 border-b border-line px-4 py-1.5 text-xs">
        <Button variant="ghost" size="icon-xs" aria-label={t(treeShown ? 'tree.hide' : 'tree.show')} aria-pressed={treeShown} onClick={() => toTree(!treeShown)}>
          <PanelLeft aria-hidden size={14} />
        </Button>
        <select className={SELECT} aria-label={t('line')} value={line.id} onChange={e => pick(e.target.value)} data-line-picker="">
          {lines.map(l => (
            <option key={l.id} value={l.id}>
              {visible(lineName(l))}
            </option>
          ))}
        </select>
        <select className={SELECT} aria-label={t('commit')} value={commit ?? ''} onChange={e => setCommit(e.target.value || undefined)} data-commit-picker="">
          <option value="">{t('wholeLine')}</option>
          {(commits?.items ?? []).map(c => (
            <option key={c.hash} value={c.hash}>
              {`${c.hash.slice(0, 9)} ${visible(c.subject)} · ${date(c.date)}`}
            </option>
          ))}
        </select>
        {commits?.more && <span className="text-ink-2">{t('moreCommits')}</span>}
        <span className="ml-auto flex items-center gap-2 text-ink-2">
          {r && (
            <>
              <span>{t('files', { count: paths.length })}</span>
              <span>·</span>
              <span data-read-at="">{t('readAt', { time: when(r.at) })}</span>
            </>
          )}
          <Button variant="ghost" size="xs" onClick={() => setAsked(n => n + 1)} data-read-again="">
            {t('readAgain')}
          </Button>
        </span>
      </div>
      {state.error !== undefined ? (
        <FailedRead error={state.error} retry={() => setAsked(n => n + 1)} />
      ) : !r ? (
        <Placeholder />
      ) : paths.length === 0 ? (
        <p className="px-6 py-8 text-sm text-ink-2">{t('noFiles')}</p>
      ) : (
        <div className="flex min-h-0 flex-1">
          {treeShown && (
            <aside aria-label={t('tree.label')} className={cn('flex w-[clamp(180px,26%,320px)] flex-none flex-col border-r border-line')}>
              <FileTree
                paths={paths}
                picked={alone !== null ? paths[alone]!.path : file}
                onFile={toAlone}
              />
            </aside>
          )}
          {alone === null ? (
            <DiffList key="all" ref={list} state={state} code={code} rows={code.rows} paging />
          ) : alone >= r.files.length ? (
            state.moreError !== undefined ? <FailedRead error={state.moreError} retry={state.more} /> : <Placeholder />
          ) : (
            <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-alone={paths[alone]!.path}>
              <div className="flex flex-none items-center gap-2 border-b border-line bg-sunken pr-2 text-xs">
                <div className="min-w-0 flex-1">
                  <FileHead f={r.files[alone]!} file={alone} code={code} />
                </div>
                <span className="flex-none text-ink-2 tabular-nums" data-file-of="">{t('fileOf', { n: alone + 1, count })}</span>
                <Button variant="ghost" size="icon-xs" aria-label={t('previousFile')} disabled={alone === 0} onClick={() => toAlone(alone - 1)} data-previous-file="">
                  <ChevronLeft aria-hidden size={14} />
                </Button>
                <Button variant="ghost" size="icon-xs" aria-label={t('nextFile')} disabled={alone + 1 >= count} onClick={() => toAlone(alone + 1)} data-next-file="">
                  <ChevronRight aria-hidden size={14} />
                </Button>
                <Button
                  variant="ghost"
                  size="xs"
                  onClick={() => {
                    toAlone(null)
                    setWanted(alone)
                  }}
                  data-all-files=""
                >
                  {t('allFiles')}
                </Button>
              </div>
              <DiffList key={alone} ref={list} state={state} code={code} rows={code.rows.slice(code.heads[alone]! + 1, code.heads[alone + 1] ?? code.rows.length)} paging={false} />
            </div>
          )}
        </div>
      )}
    </div>
  )
}
