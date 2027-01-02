// What another wrote, as the page draws it: a control character as its symbol, and every
// invisible or reordering character (the direction controls, the zero-width joiners and spaces,
// the word joiner, a byte order mark, a filler, the tags) as its code point, so two texts that
// differ never look the same. One class: Unicode's Default_Ignorable_Code_Point (security.md).
import { describe, expect, it } from 'vitest'
import { editedStrict, visible, visibleStrict } from './visible'

describe('visible', () => {
  it('a zero-width joiner between two letters is shown, as the direction controls are (P1-5)', () => {
    expect(visible('ab')).toBe('ab')
    expect(visible('a‍b')).toBe('a⟨U+200D⟩b')
  })

  it('an ignorable inside a well-formed emoji sequence stays as written; next to anything else it is shown', () => {
    const everyday = [
      '\u2764\ufe0f', // a red heart
      '\u26a0\ufe0f', // a warning sign
      '\u{1f468}\u200d\u{1f469}\u200d\u{1f467}', // a family
      '\u{1f3f3}\ufe0f\u200d\u{1f308}', // a rainbow flag
      '\u{1f9d1}\u{1f3fd}\u200d\u{1f4bb}', // a technologist, with a skin tone
      '\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}', // the flag of England (tags)
      '1\ufe0f\u20e3', // a keycap
    ]
    for (const e of everyday) expect(visible(`done ${e} ok`)).toBe(`done ${e} ok`)
    expect(visible('a\ufe0f')).toBe('a⟨U+FE0F⟩')
    expect(visible('\u{1f600}\u200d')).toBe('\u{1f600}⟨U+200D⟩')
    expect(visible('a\u200d\u{1f600}')).toBe('a⟨U+200D⟩\u{1f600}')
    expect(visible('\u{1f3f4}\u{e0067}')).toBe('\u{1f3f4}⟨U+E0067⟩')
  })

  it('of the tag sequences, only the three recognised subdivision flags stay; any other is shown', () => {
    const flag = (tags: string) => `\u{1f3f4}${[...tags].map(c => String.fromCodePoint(0xe0000 + c.charCodeAt(0))).join('')}\u{e007f}`
    for (const f of ['gbeng', 'gbsct', 'gbwls']) expect(visible(flag(f))).toBe(flag(f))
    // Well formed, recognised by nobody: each tag as its code point.
    expect(visible(flag('gbabc'))).toBe('\u{1f3f4}⟨U+E0067⟩⟨U+E0062⟩⟨U+E0061⟩⟨U+E0062⟩⟨U+E0063⟩⟨U+E007F⟩')
    expect(visible(flag('ushi'))).toBe('\u{1f3f4}⟨U+E0075⟩⟨U+E0073⟩⟨U+E0068⟩⟨U+E0069⟩⟨U+E007F⟩')
  })

  it('every invisible or reordering character is its code point; text, tabs and newlines stay', () => {
    expect(visible('​‌⁠⁡﻿­᠎ㅤ')).toBe('⟨U+200B⟩⟨U+200C⟩⟨U+2060⟩⟨U+2061⟩⟨U+FEFF⟩⟨U+00AD⟩⟨U+180E⟩⟨U+3164⟩')
    expect(visible('x‮txt⁦‏؜')).toBe('x⟨U+202E⟩txt⟨U+2066⟩⟨U+200F⟩⟨U+061C⟩')
    // A tag character is outside the first plane: its whole code point.
    expect(visible('\u{e0041}')).toBe('⟨U+E0041⟩')
    expect(visible('a\tb\nc 中文 שלום')).toBe('a\tb\nc 中文 שלום')
    expect(visible('\u0000\u001b\u007f')).toBe('␀␛␡')
  })

  it('a line or paragraph separator is its code point: WebKit starts a line at one, and a title would read as several', () => {
    expect(visible('one\u2028d9 v8 two\u2029three')).toBe('one⟨U+2028⟩d9 v8 two⟨U+2029⟩three')
  })
})

describe('editedStrict: the text, once what visibleStrict shows of it was edited', () => {
  const s = '/a\u202e\u200b b\u00a0c\u{1f600}'
  const shown = visibleStrict(s)
  it.each([
    ['nothing changed', shown, s],
    ['put in before', `~${shown}`, `~${s}`],
    ['put in between two marks', shown.replace('⟩⟨', '⟩x⟨'), s.replace('\u202e', '\u202ex')],
    ['put in after', `${shown}!`, `${s}!`],
    ['one mark of two taken out, the first', shown.replace('⟨U+202E⟩', ''), s.replace('\u202e', '')],
    ['and the second', shown.replace('⟨U+200B⟩', ''), s.replace('\u200b', '')],
    ['a mark that lost its end', shown.replace('⟨U+00A0⟩', '⟨U+00A0'), s.replace('\u00a0', '')],
    ['its beginning', shown.replace('⟨U+00A0⟩', 'U+00A0⟩'), s.replace('\u00a0', '')],
    ['a letter within', shown.replace('⟨U+00A0⟩', '⟨U+0A0⟩'), s.replace('\u00a0', '')],
    ['a mark written over with as many letters', shown.replace('⟨U+00A0⟩', 'letters'), s.replace('\u00a0', 'letters')],
    ['an emoji changed for one that begins alike', shown.replace('\u{1f600}', '\u{1f601}'), s.replace('\u{1f600}', '\u{1f601}')],
    ['all of it', '/x', '/x'],
    ['emptied', '', ''],
  ])('%s', (_, now, text) => expect(editedStrict(s, now)).toBe(text))

  it('the letters of a mark that the text itself has are its own', () => expect(editedStrict('/⟨U+202E⟩', '/⟨U+202E⟩x')).toBe('/⟨U+202E⟩x'))
})

describe('visibleStrict: for a command, a folder, a path (no emoji exception)', () => {
  it('shows every invisible or reordering character, inside an emoji sequence too', () => {
    expect(visibleStrict('rm \u{1f468}\u200d\u{1f469}')).toBe('rm \u{1f468}⟨U+200D⟩\u{1f469}')
    expect(visibleStrict('\u00a9\u200d\u00ae \u2764\ufe0f')).toBe('\u00a9⟨U+200D⟩\u00ae \u2764⟨U+FE0F⟩')
    expect(visibleStrict('a\u202eb\u001b[2J\u007f\tx\ny')).toBe('a⟨U+202E⟩b␛[2J␡\tx\ny')
  })

  it('shows a line or paragraph separator too', () => {
    expect(visibleStrict('rm\u2028-rf\u2029x')).toBe('rm⟨U+2028⟩-rf⟨U+2029⟩x')
  })

  it('shows a space that could pass for the plain one, and the marks of an annotation', () => {
    expect(visibleStrict('rm -rf ./build\u00a0cache')).toBe('rm -rf ./build⟨U+00A0⟩cache')
    const marked = [0x00a0, 0x1680, ...Array.from({ length: 11 }, (_, k) => 0x2000 + k), 0x202f, 0x205f, 0xfff9, 0xfffa, 0xfffb, 0xfffc]
    for (const c of marked) expect(visibleStrict(`a${String.fromCodePoint(c)}b`)).toBe(`a⟨U+${c.toString(16).toUpperCase().padStart(4, '0')}⟩b`)
  })

  it('leaves the plain space, the tab and the wide space of Chinese and Japanese, at the end of a line too', () => {
    const s = 'a b\tc\u3000\u4e2d \t\nd '
    expect(visibleStrict(s)).toBe(s)
  })

  it('draws as visible does where no emoji sequence and no such space is', () => {
    const s = 'cd /tmp/\u200bx && echo \u202e\u0007'
    expect(visibleStrict(s)).toBe(visible(s))
    // A message, a name and a line of code keep their spaces as written.
    expect(visible('10\u00a0km\u202f\ufffc')).toBe('10\u00a0km\u202f\ufffc')
  })
})
