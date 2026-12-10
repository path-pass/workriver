// A diff in an output's row (page.md 5.3: a file change's diff by diff2html, or as raw text when
// it cannot be drawn, the user's decision of 2026-11-29). diff2html is loaded when a diff is
// first drawn (15, item 13); it escapes the diff's text itself, so its output is markup of its
// own, never the harness's. Each file's name is drawn by the page above its hunks, as text
// (diff2html's own file header stays hidden: its words are not the page's). Drawn again only
// when its text changed; one over `LARGE` is shown folded as plain text.
import { memo, useEffect, useState } from 'react'
import { LARGE, Plain, visible } from './text'

type Drawn = { name: string; html: string }[]

export const Diff = memo(function Diff({ text }: { text: string }) {
  const large = text.length > LARGE
  const [drawn, setDrawn] = useState<Drawn | null | undefined>(undefined)
  useEffect(() => {
    if (large) return
    let alive = true
    void import('diff2html').then(({ parse, html }) => {
      if (!alive) return
      const files = parse(text)
      const name = (f: (typeof files)[number]) => (f.isRename ? `${f.oldName} → ${f.newName}` : f.newName === '/dev/null' ? f.oldName : f.newName)
      setDrawn(files.length > 0 ? files.map(f => ({ name: name(f), html: html([f], { drawFileList: false, outputFormat: 'line-by-line', matching: 'lines', diffStyle: 'word' }) })) : null)
    })
    return () => {
      alive = false
    }
  }, [text, large])
  if (large || drawn === null) return <Plain text={text} />
  if (drawn === undefined) return null
  return (
    <div className="flex flex-col gap-1" data-diff="">
      {drawn.map((f, k) => (
        <div key={k}>
          <p className="font-mono text-xs text-ink-2" data-diff-file="">
            {visible(f.name)}
          </p>
          <div className="diff text-xs" dangerouslySetInnerHTML={{ __html: f.html }} />
        </div>
      ))}
    </div>
  )
})
