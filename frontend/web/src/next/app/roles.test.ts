/// <reference types="node" />
// The style sheet is read as a file (from frontend/web, where the tests run): vitest gives a
// style sheet's import no text.
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { CHOICE, NEED, PICKED, RAIL_ACT, RAIL_TONE, TONE } from './roles'

const css = readFileSync('src/next/app/next.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')

/** The declarations of the rule whose selector is `sel`, exactly. */
function rule(sel: string): string {
  const esc = sel.replace(/[.*+?^${}()|[\]\\:]/g, '\\$&')
  const m = new RegExp(`(^|\\})\\s*${esc}\\s*\\{([^}]*)\\}`).exec(css)
  if (!m) throw new Error(`no rule ${sel}`)
  return m[2]!
}

describe('colour roles (page.md 2; presentation.md)', () => {
  it('focus_and_picked_are_ink_and_what_you_act_on_is_violet', () => {
    // Focus and picked take the ink mark: the text's own ink, the rail's on the rail.
    expect(rule(':root:root')).toMatch(/--mark:\s*var\(--ink\)/)
    expect(rule(':root:root')).toMatch(/--ring:\s*var\(--ink\)/)
    expect(rule(':root .rail')).toMatch(/--mark:\s*var\(--rail-ink\)/)
    expect(rule(':root .rail')).toMatch(/--ring:\s*var\(--rail-ink\)/)
    expect(rule(':focus-visible')).toMatch(/outline:\s*2px solid var\(--mark\)/)
    expect(rule('.picked::before')).toMatch(/background:\s*var\(--mark\)/)
    expect(rule('.picked::before')).toMatch(/width:\s*2px/)
    expect(rule('.picked .picked-title')).toMatch(/font-weight:\s*6[05]0/)
    // A switch's picked choice is picked: the ink too (e2e/rules.spec.ts reads it rendered).
    expect(CHOICE).toBe('picked-choice')
    expect(rule('.picked-choice')).toMatch(/color:\s*var\(--mark\)/)
    // No picked or focus rule names violet.
    for (const sel of [':root:root', ':root .rail', ':focus-visible', '.picked::before', '.picked .picked-title', '.picked-choice']) expect(rule(sel)).not.toMatch(/you/)
    // What waits for you and the primary action are violet.
    expect(PICKED).toBe('picked')
    expect(NEED).toBe('need')
    expect(rule('.need')).toMatch(/background:\s*var\(--you\)/)
    expect(rule('.next-page .rail .need')).toMatch(/background:\s*var\(--rail-you\)/)
    expect(RAIL_ACT).toMatch(/--rail-you/)
    expect(RAIL_TONE.you).toMatch(/--rail-you/)
    expect(TONE.you).toMatch(/you/)
    // And only those: no other state's colour is violet.
    for (const tone of ['neutral', 'amber', 'hold', 'water'] as const) {
      expect(RAIL_TONE[tone]).not.toMatch(/you/)
      expect(TONE[tone]).not.toMatch(/you/)
    }
  })
})
