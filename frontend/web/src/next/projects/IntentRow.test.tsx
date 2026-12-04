import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { SizeMark } from './IntentRow'

describe("an intent's size after its title (page.md 4, decision 130)", () => {
  it('size_is_carried_and_shown: the letter, quiet, in mono, no box and no colour', () => {
    for (const size of ['S', 'M', 'L'] as const) {
      const html = renderToStaticMarkup(<SizeMark size={size} />)
      expect(html).toContain(`data-size="${size}"`)
      expect(html).toContain(`>${size}</span>`)
      expect(html).toContain('font-mono')
      expect(html).toContain('text-[10px]')
      expect(html).toContain('text-rail-ink-2')
      expect(html).not.toMatch(/border|bg-|rounded/)
    }
  })

  it('draws nothing when the intent has no size', () => {
    expect(renderToStaticMarkup(<SizeMark size={null} />)).toBe('')
  })
})
