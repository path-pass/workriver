// Longer text an agent or the user wrote, folded when long.
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useT } from '@/i18n'

/** A long text's first lines, with "show more"; `text` is what `children` draw. */
export function Folded({ text, children }: { text: string; children: ReactNode }) {
  const { t } = useT()
  const outer = useRef<HTMLDivElement>(null)
  const inner = useRef<HTMLDivElement>(null)
  const [long, setLong] = useState(false)
  // Opened for this text: another task's text starts cut again.
  const [opened, setOpened] = useState<string | null>(null)
  const all = opened === text
  // Measured while cut, and again when the rendered Markdown replaces the plain text.
  useEffect(() => {
    const o = outer.current, i = inner.current
    if (!o || !i) return
    const check = () => setLong(i.offsetHeight > o.clientHeight + 1)
    const watch = new ResizeObserver(check)
    watch.observe(i)
    watch.observe(o)
    return () => watch.disconnect()
  }, [])
  return (
    <div>
      <div ref={outer} className="prose-fold" data-cut={(!all && long) || undefined} data-all={all || undefined}><div ref={inner}>{children}</div></div>
      {(long || all) && (
        <button type="button" aria-expanded={all} className="mt-0.5 rounded-sm text-[11px] font-semibold text-ink-2 hover:text-ink" onClick={() => setOpened(all ? null : text)}>
          {t(all ? 'rail.noteLess' : 'rail.noteMore')}
        </button>
      )}
    </div>
  )
}
