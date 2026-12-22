// A diff in an output's row (page.md 5.3: a file change's diff, or as raw text when it cannot be
// drawn, the user's decision of 2026-11-29). lib/patch.ts reads the text into files, hunks and
// lines, cut at its line breaks alone (a file's text never becomes the diff's structure); the
// page draws each as a text node (the harness's text is text, and the page writes no markup of
// its own: attachments/files.test.tsx): each file's name, git's lines about it (a mode, a rename,
// a binary file) as written, then its hunks, each hunk's header, each line with its mark and its
// tint, git's line about a missing newline after the line it follows. Read again only when its text changed; one over `LARGE` is shown folded as plain text,
// and so is a text the reader does not account for whole (lib/patch.ts: its one rule).
import { Fragment, memo, useMemo, type ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { MARK_TONE, TINT } from '../../lib/diffTone'
import { NO_EOL, readPatch, type PatchFile } from '../../lib/patch'
import { LARGE, Plain } from './text'

const MARK = { insert: '+', delete: '-', context: ' ' } as const

/** A file's name: both when they differ and neither is /dev/null (a move), else the one that is not. */
const namesOf = ({ from = '', to = '' }: PatchFile) => (from === '/dev/null' ? [to] : to === '/dev/null' || to === from ? [from] : [from, to])

type Paths = { draw(path: string): ReactNode; note(paths: string[]): ReactNode }

export const Diff = memo(function Diff({ text, paths }: { text: string; paths?: Paths }) {
  const large = text.length > LARGE
  const files = useMemo(() => (large ? null : readPatch(text)), [text, large])
  if (!files?.length) return <Plain text={text} />
  return (
    <div className="flex flex-col gap-1" data-diff="">
      {paths?.note(files.flatMap(namesOf))}
      {files.map((f, k) => (
        <div key={k}>
          <p className="font-mono text-xs text-ink-2" data-diff-file="">
            {namesOf(f).map((name, i) => (
              <Fragment key={i}>{i > 0 && ' → '}{paths ? paths.draw(name) : visible(name)}</Fragment>
            ))}
          </p>
          {f.heads.map((h, n) => (
            <p key={n} className="font-mono text-xs whitespace-pre text-ink-2" data-diff-head="">
              {visible(h)}
            </p>
          ))}
          <div className="overflow-x-auto font-mono text-xs leading-5">
            {f.hunks.map((h, n) => (
              <div key={n}>
                <p className="bg-sunken px-2 whitespace-pre text-ink-2">{visible(h.header)}</p>
                {h.lines.map((l, i) => (
                  <Fragment key={i}>
                    <p className={cn('px-2 whitespace-pre', TINT[l.type])} data-line={l.type}>
                      <span className={cn('inline-block w-[2ch] select-none', MARK_TONE[l.type])}>{MARK[l.type]}</span>
                      {visible(l.text)}
                    </p>
                    {l.noNewline && (
                      <p className={cn('px-2 whitespace-pre text-ink-2', TINT[l.type])} data-no-newline={l.type}>
                        {NO_EOL}
                      </p>
                    )}
                  </Fragment>
                ))}
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  )
})
