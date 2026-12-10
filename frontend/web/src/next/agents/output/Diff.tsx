// A diff in an output's row (page.md 5.3: a file change's diff by diff2html, or as raw text when
// it cannot be drawn, the user's decision of 2026-11-29). diff2html is loaded when a diff is
// first drawn (15, item 13); it escapes the diff's text itself, so its output is markup of its
// own, never the harness's.
import { useEffect, useState } from 'react'
import { Plain } from './text'

export function Diff({ text }: { text: string }) {
  const [drawn, setDrawn] = useState<string | null | undefined>(undefined)
  useEffect(() => {
    let alive = true
    void import('diff2html').then(({ parse, html }) => {
      if (!alive) return
      const files = parse(text)
      setDrawn(files.length > 0 ? html(files, { drawFileList: false, outputFormat: 'line-by-line', matching: 'lines', diffStyle: 'word' }) : null)
    })
    return () => {
      alive = false
    }
  }, [text])
  if (drawn === undefined) return null
  if (drawn === null) return <Plain text={text} />
  return <div className="diff text-xs" data-diff="" dangerouslySetInnerHTML={{ __html: drawn }} />
}
