// A diff in an output's row (page.md 5.3: a file change's diff by diff2html, or as raw text when
// it cannot be drawn, the user's decision of 2026-11-29). diff2html's parser is loaded when a diff
// is first drawn (15, item 13) and reads the text into files, hunks and lines; the page draws
// each as a text node (the harness's text is text, and the page writes no markup of its own:
// attachments/files.test.tsx): each file's name above its hunks, each hunk's header, each line
// with its mark and its tint. Drawn again only when its text changed; one over `LARGE` is shown
// folded as plain text.
import { memo, useEffect, useState } from 'react'
import type { DiffFile } from 'diff2html/lib/types'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { LARGE, Plain } from './text'

const TINT = { insert: 'bg-[var(--add-row)]', delete: 'bg-[var(--del-row)]', context: '' } as const
const MARK_TONE = { insert: 'text-[color:var(--add)]', delete: 'text-[color:var(--del)]', context: 'text-ink-2' } as const

/** A file's name: both when they differ and neither is /dev/null (a move), else the one that is not. */
const nameOf = ({ oldName, newName }: DiffFile) =>
  oldName === '/dev/null' ? newName : newName === '/dev/null' || newName === oldName ? oldName : `${oldName} → ${newName}`

export const Diff = memo(function Diff({ text }: { text: string }) {
  const large = text.length > LARGE
  const [files, setFiles] = useState<DiffFile[] | null | undefined>(undefined)
  useEffect(() => {
    if (large) return
    let alive = true
    void import('diff2html').then(({ parse }) => {
      if (!alive) return
      const parsed = parse(text)
      setFiles(parsed.length > 0 ? parsed : null)
    })
    return () => {
      alive = false
    }
  }, [text, large])
  if (large || files === null) return <Plain text={text} />
  if (files === undefined) return null
  return (
    <div className="flex flex-col gap-1" data-diff="">
      {files.map((f, k) => (
        <div key={k}>
          <p className="font-mono text-xs text-ink-2" data-diff-file="">
            {visible(nameOf(f))}
          </p>
          <div className="overflow-x-auto font-mono text-xs leading-5">
            {f.blocks.map((b, h) => (
              <div key={h}>
                <p className="bg-sunken px-2 whitespace-pre text-ink-2">{visible(b.header)}</p>
                {b.lines.map((l, i) => (
                  // A line's content as diff2html reads it begins with its mark (+, -, a space).
                  <p key={i} className={cn('px-2 whitespace-pre', TINT[l.type])} data-line={l.type}>
                    <span className={cn('inline-block w-[2ch] select-none', MARK_TONE[l.type])}>{l.content.slice(0, 1)}</span>
                    {visible(l.content.slice(1))}
                  </p>
                ))}
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  )
})
