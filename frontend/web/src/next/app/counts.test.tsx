// The flow's counts on the middle's title line (page.md 15 item 2, `task_counts`).
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Counts } from './Middle'

it('shows the counts there are, in the order of what moves first, quietly', () => {
  const html = renderToStaticMarkup(<Counts counts={{ todo: 5, delivered: 12, doing: 3, dropped: 0 }} />)
  expect(html).toContain('>3 doing · 5 to do · 12 delivered<')
  expect(html).toContain('text-ink-2')
  expect(renderToStaticMarkup(<Counts counts={{ dropped: 0 }} />)).toBe('')
})
