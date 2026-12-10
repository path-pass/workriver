import { describe, expect, it } from 'vitest'
import { bareLinks } from './links'

const shown = (text: string) => bareLinks(text).map(f => [text.slice(f.start, f.end), f.url])

describe('one detector of bare links (decisions 136, 147)', () => {
  it('takes the earlier of the library\'s end and the CJK rule\'s', () => {
    expect(shown('看 https://example.invalid/docs说明 和 https://a日本.jp/x。')).toEqual([
      ['https://example.invalid/docs', 'https://example.invalid/docs'],
      ['https://a日本.jp/x', 'https://a日本.jp/x'],
    ])
  })

  it('asks the library again of what the CJK rule cut off', () => {
    expect(shown('https://one.invalid/a、https://two.invalid/b')).toEqual([
      ['https://one.invalid/a', 'https://one.invalid/a'],
      ['https://two.invalid/b', 'https://two.invalid/b'],
    ])
  })

  it('an address is a mailto link shown as written', () => {
    expect(shown('ask a@example.invalid')).toEqual([['a@example.invalid', 'mailto:a@example.invalid']])
  })

  it('a URL needs a scheme of the web: no ftp: link, no link of a scheme-relative //host', () => {
    expect(bareLinks('get ftp://h.example/x')).toEqual([])
    expect(bareLinks('see //evil.example/x')).toEqual([])
  })

  it('plain text with no link has none', () => {
    expect(bareLinks('src/app/main.ts, www.example.invalid')).toEqual([])
  })
})
