// What another wrote, as the page draws it: a control character as its symbol, and every
// invisible or reordering character (the direction controls, the zero-width joiners and spaces,
// the word joiner, a byte order mark, a filler, the tags) as its code point, so two texts that
// differ never look the same. One class: Unicode's Default_Ignorable_Code_Point (security.md).
import { describe, expect, it } from 'vitest'
import { visible } from './visible'

describe('visible', () => {
  it('a zero-width joiner between two letters is shown, as the direction controls are (P1-5)', () => {
    expect(visible('ab')).toBe('ab')
    expect(visible('a‍b')).toBe('a⟨U+200D⟩b')
  })

  it('every invisible or reordering character is its code point; text, tabs and newlines stay', () => {
    expect(visible('​‌⁠⁡﻿­᠎ㅤ')).toBe('⟨U+200B⟩⟨U+200C⟩⟨U+2060⟩⟨U+2061⟩⟨U+FEFF⟩⟨U+00AD⟩⟨U+180E⟩⟨U+3164⟩')
    expect(visible('x‮txt⁦‏؜')).toBe('x⟨U+202E⟩txt⟨U+2066⟩⟨U+200F⟩⟨U+061C⟩')
    // A tag character is outside the first plane: its whole code point.
    expect(visible('\u{e0041}')).toBe('⟨U+E0041⟩')
    expect(visible('a\tb\nc 中文 שלום')).toBe('a\tb\nc 中文 שלום')
    expect(visible('\u0000\u001b\u007f')).toBe('␀␛␡')
  })
})
