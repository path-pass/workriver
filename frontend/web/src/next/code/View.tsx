// The middle's "code" of an intent (page.md 5.2): a line picker and a commit picker at the
// top, the tree of changed files on the left, the diff beside it. The lines are the intent
// read's (the middle's one read, handed down as to the flow and the agents); a line's code is
// read when it is shown and on "read again" (reading.ts). **A notice never replaces code that is
// shown**: what there is of the line's code is read again on one, and the code itself only where
// none had arrived; that newer code waits is said on the one line under the pickers (hint.ts),
// beside "read again". The line and the commit picked are the view's, not the address's (3.3 names
// neither).
//
// The diff shows every file in one list, or one file alone: a file picked in the tree is shown
// alone, with its head held above it, "previous file / next file" (J / K, 13's keys of a list)
// and "all files", which gives the list back at that file. The list is shown first (a small
// change is read fastest that way); the last choice is kept for the session, in memory only.
import { useEffect, useRef, useState } from 'react'
import { ChevronLeft, ChevronRight, PanelLeft } from 'lucide-react'
import { cn } from '@/lib/utils'
import { recall, remember } from '@/lib/storage'
import { visible } from '@/content/visible'
import { Tip } from '@/ui/Tip'
import { Button } from '@/ui/primitives/button'
import * as calls from '../api/calls'
import { Refused, Unreachable } from '../api/client'
import type { Commit, IntentOne, Line } from '../api/wire'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { FailedRead, Placeholder, useRefusalWords } from '../app/frames'
import { plainKey } from '../lib/keys'
import { DiffList, FileHead } from './DiffList'
import { useExpand } from './expand'
import { useHint } from './hint'
import { useReading, type First } from './reading'
import { useCodeText } from './text'
import { FileTree } from './FileTree'

type IntentAddress = Extract<Address, { kind: 'intent' }>

const TREE = 'workriver.next.code.tree'
/** One file alone was the last choice: kept while the page lives, never stored. */
let aloneLast = false
const SELECT = 'h-7 max-w-[22rem] min-w-0 truncate rounded-sm border border-line bg-surface px-1.5 text-xs text-ink'

/** The lines that produce code: those that name a repository and a branch, in the line key's order. */
export const codeLines = (parts: IntentOne) => (parts.lines ?? []).filter(l => l.repository !== null && l.branch !== null)

export function CodeView({ address, parts }: { address: IntentAddress; parts: IntentOne }) {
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
  const hint = useHint()
  const failure = useRefusalWords()
  const [commit, setCommit] = useState<string | undefined>(undefined)
  const [asked, setAsked] = useState(0)
  const state = useReading(line.id, commit, asked)
  const r = state.reading
  // Read once for each answer that there is code: a copy lost since would have it read for ever.
  // A read that got no answer waits as well: the stream's return asks what there is again.
  // `projects`: its machine cut off, back or removed.
  const { data: there, error: unknown, retry: askThere } = useLive(`code:${line.id}`, ['code', 'projects'], () => calls.lineCode(line.id))
  // Read by the reader's own press: once it has answered, what there is is asked again, for it can
  // have changed with no notice yet. By a press alone: each answer to it can have the code read.
  const pressed = useRef(false)
  const readAgain = () => {
    pressed.current = true
    setAsked(n => n + 1)
  }
  useEffect(() => {
    if (!pressed.current || (!r && state.error === undefined)) return
    pressed.current = false
    askThere()
  }, [r, state.error, askThere])
  const notArrived = state.error instanceof Refused && state.error.refusal.code === 'diff.not_arrived'
  // Said over the code, or, where none has arrived, in its place.
  const said = there ? hint(line, notArrived ? { ...there, copy: { state: 'none' } } : there, r?.first.pair) : null
  const words = notArrived ? null : said
  const waits = state.error instanceof Unreachable || notArrived
  const used = useRef<typeof there>(undefined)
  useEffect(() => {
    if (!waits || there?.copy.state !== 'held' || used.current === there) return
    used.current = there
    setAsked(n => n + 1)
  }, [waits, there])
  const code = useExpand(line.id, commit, r)
  // The line's commits as last listed: kept while another reading of the line is on its way.
  const [commits, setCommits] = useState<{ items: Commit[]; more: boolean } | null>(null)
  useEffect(() => {
    if (r?.first.commits) setCommits({ items: r.first.commits, more: r.first.more_commits ?? false })
  }, [r?.first])
  const [treeShown, setTreeShown] = useState(() => recall(TREE) !== 'hidden')
  const [file, setFile] = useState<string | null>(null)
  // The row the list of every file starts at: the file it was left for, when it comes back.
  const [top, setTop] = useState(0)
  // The file shown alone, of this reading; a new reading starts as the last choice was.
  const [mode, setMode] = useState<{ of?: First; file: number | null }>({ file: null })
  const alone = !r ? null : mode.of === r.first ? mode.file : aloneLast ? 0 : null
  const toAlone = (f: number | null) => {
    aloneLast = f !== null
    setMode({ of: r!.first, file: f })
    if (f !== null) setFile(r!.first.paths![f]!.path)
  }
  const count = r?.first.paths?.length ?? 0

  // A file shown alone that is not read yet is read up to, a page at a time.
  useEffect(() => {
    if (alone === null || !r || alone < r.files.length) return
    if (!state.paging && state.moreError === undefined && r.next) state.more()
  }, [alone, r, state])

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
              {`${c.hash.slice(0, 9)} ${visible(c.subject)} · ${visible(date(c.date))}`}
            </option>
          ))}
        </select>
        {commits?.more && <span className="text-ink-2">{t('moreCommits')}</span>}
      </div>
      {/* One line, or two where it is narrow, always there: what comes to be said of the code moves nothing. */}
      <div className="@container/said flex-none border-b border-line text-xs">
        <div className="flex h-8 items-center gap-2 px-4 @max-[560px]/said:h-14 @max-[560px]/said:flex-col @max-[560px]/said:items-stretch @max-[560px]/said:gap-0 @max-[560px]/said:py-1">
          <Tip text={words}>
            <span className="min-w-0 flex-1 truncate" data-code-hint="">{words}</span>
          </Tip>
          <span className="flex min-w-0 flex-none items-center gap-2 text-ink-2 @max-[560px]/said:gap-1">
            {r && (
              <>
                <span className="truncate">{t('files', { count: paths.length + (r.first.more_paths ?? 0) })}</span>
                <span>·</span>
                <span className="flex-none" data-read-at="">{t('readAt', { time: when(r.at) })}</span>
              </>
            )}
            <Button variant="ghost" size="xs" className="ml-auto" onClick={readAgain} data-read-again="">
              {t('readAgain')}
            </Button>
          </span>
        </div>
      </div>
      {notArrived && !there && !unknown ? (
        <Placeholder />
      ) : notArrived ? (
        <p className="px-6 py-8 text-sm text-ink-2" data-no-code-yet="">{said ?? failure(state.error)}</p>
      ) : state.error !== undefined ? (
        <FailedRead error={state.error} retry={readAgain} />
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
                more={r.first.more_paths ?? 0}
                picked={alone !== null ? paths[alone]!.path : file}
                onFile={toAlone}
              />
            </aside>
          )}
          {alone === null ? (
            <DiffList key="all" state={state} code={code} rows={code.rows} paging top={top} />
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
                    setTop(code.heads[alone]!)
                    toAlone(null)
                  }}
                  data-all-files=""
                >
                  {t('allFiles')}
                </Button>
              </div>
              <DiffList key={alone} state={state} code={code} rows={code.rows.slice(code.heads[alone]! + 1, code.heads[alone + 1] ?? code.rows.length)} paging={false} />
            </div>
          )}
        </div>
      )}
    </div>
  )
}
