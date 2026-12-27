// What an agent wrote is untrusted: the renderer shows raw HTML as its text, keeps unsafe link
// protocols out, opens links without access to this page, and never fetches an image.
import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import MarkdownView, { webOnly } from './Markdown'
import { NavigateContext } from './navigation'

const html = (text: string, onFile?: (path: string) => void) => renderToStaticMarkup(<MarkdownView text={text} onFile={onFile} />)

describe('Markdown an agent wrote', () => {
  it('shows raw HTML as its text, inline and as a block, and makes nothing of it', () => {
    const out = html('Hi <script>alert(1)</script> <b onclick="x()">bold</b>\n\n<div><img src=x onerror="alert(2)"></div>\n\n<iframe src="https://example.invalid"></iframe>')
    for (const bad of ['<script', '<img', '<iframe', '<div><img', '<b']) expect(out).not.toContain(bad)
    const host = document.createElement('div')
    host.innerHTML = out
    expect(host.textContent!.replace(/\n/g, '')).toBe('Hi <script>alert(1)</script> <b onclick="x()">bold</b><div><img src=x onerror="alert(2)"></div><iframe src="https://example.invalid"></iframe>')
  })

  // Who reads the text decides on it: no word of it is left out without a sign.
  it.each([
    ['a block of markup, alone', '<div>Only on a Mac.</div>'],
    ['a comment', 'Ready. <!-- Only on a Mac. -->'],
    ['an attribute', '<p title="Only on a Mac.">x</p>'],
    ['an instruction', '<?Only on a Mac.?>'],
    ['a definition nothing refers to', '[x]: https://example.invalid "Only on a Mac."'],
    ["a used definition's title", '[x]\n\n[x]: https://example.invalid "Only on a Mac."'],
    ['a second definition of one name', '[x]\n\n[x]: https://example.invalid\n[x]: https://example.invalid "Only on a Mac."'],
    ['a footnote nothing refers to', 'Ready.\n\n[^1]: Only on a Mac.'],
    ['a second footnote of one name', 'Ready[^1].\n\n[^1]: Yes.\n\n[^1]: Only on a Mac.'],
    ['a definition in a quote', '> [x]: https://example.invalid "Only on a Mac."'],
    ['a cell past the head', '| a |\n| - |\n| b | Only on a Mac. |'],
    ["the words after a code block's language", '```sh Only on a Mac.\nmake\n```'],
    ["a link's title", '[docs](https://example.invalid "Only on a Mac.")'],
    ["an image's title", '![docs](https://example.invalid/a.png "Only on a Mac.")'],
  ])('loses no words: %s', (_, text) => {
    const host = document.createElement('div')
    host.innerHTML = html(text)
    expect(host.textContent!.split('Only on a Mac.')).toHaveLength(2)
  })

  it('shows a used definition and a used footnote once, as Markdown does', () => {
    const host = document.createElement('div')
    host.innerHTML = html('[docs][x], see[^1]\n\n[x]: https://example.invalid/a\n\n[^1]: the note')
    expect(host.querySelector('a')!.getAttribute('href')).toBe('https://example.invalid/a')
    expect(host.textContent!.split('the note')).toHaveLength(2)
    expect(host.textContent).not.toContain('[x]:')
  })

  it('keeps unsafe link protocols out of links', () => {
    for (const url of ['javascript:alert(1)', 'JaVaScRiPt:alert(1)', 'data:text/html,<script>alert(1)</script>', 'vbscript:msgbox(1)']) {
      const out = html(`[click](${url})`)
      expect(out).not.toMatch(/href="(javascript|data|vbscript):/i)
      expect(out).toContain('click')
    }
  })

  it('opens links in a new tab with no access to this one', () => {
    const out = html('[docs](https://example.invalid/u1/3) and <https://example.invalid/auto>')
    expect(out).toContain('<a href="https://example.invalid/u1/3" target="_blank" rel="noopener noreferrer">docs</a>')
    expect(out).toContain('<a href="https://example.invalid/auto" target="_blank" rel="noopener noreferrer">')
  })

  it.each([
    ['http://127.0.0.1:8000/u1/3。在 11/20 更新', '/u1/3', 'http://127.0.0.1:8000/u1/3', '。在 11/20 更新'],
    ['（https://example.invalid/docs）', 'https://example.invalid/docs', 'https://example.invalid/docs', '）'],
    ['https://example.invalid/docsはこちら', 'https://example.invalid/docs', 'https://example.invalid/docs', 'はこちら'],
    ['https://example.invalid日本', 'https://example.invalid', 'https://example.invalid', '日本'],
    ['https://example.invalid。次へ', 'https://example.invalid', 'https://example.invalid', '。次へ'],
    ['https&colon;//example.invalid/docs日本', 'https://example.invalid/docs', 'https://example.invalid/docs', '日本'],
    ['https://a日本.jp/docsはこちら', 'https://a%E6%97%A5%E6%9C%AC.jp/docs', 'https://a日本.jp/docs', 'はこちら'],
    ['https://例え.テスト/docsはこちら', 'https://%E4%BE%8B%E3%81%88.%E3%83%86%E3%82%B9%E3%83%88/docs', 'https://例え.テスト/docs', 'はこちら'],
    ['https://example.invalid/docs.', 'https://example.invalid/docs', 'https://example.invalid/docs', '.'],
    ['“https://example.invalid/docs”', 'https://example.invalid/docs', 'https://example.invalid/docs', '”'],
    ['‘https://example.invalid/docs’', 'https://example.invalid/docs', 'https://example.invalid/docs', '’'],
    ['https://example.invalid/docs“说明”', 'https://example.invalid/docs', 'https://example.invalid/docs', '“说明”'],
    ['https://example.invalid/docs‘说明’', 'https://example.invalid/docs', 'https://example.invalid/docs', '‘说明’'],
    ['https://example.invalid/docs——说明', 'https://example.invalid/docs', 'https://example.invalid/docs', '——说明'],
    ['https://example.invalid/docs……', 'https://example.invalid/docs', 'https://example.invalid/docs', '……'],
  ])('ends a bare link at its boundary in %s', (markdown, href, label, trailing) => {
    const host = document.createElement('div')
    host.innerHTML = html(markdown)
    const link = host.querySelector('a')!
    expect(link.getAttribute('href')).toBe(href)
    expect(link.textContent).toBe(label)
    expect(link.nextSibling?.textContent).toBe(trailing)
  })

  it.each([
    ['https://one.invalid/docs、https://two.invalid/docs', [
      ['https://one.invalid/docs', 'https://one.invalid/docs'],
      ['https://two.invalid/docs', 'https://two.invalid/docs'],
    ]],
    ['https://one.invalid/docs和http://two.invalid/docs，http://three.invalid/docs。', [
      ['https://one.invalid/docs', 'https://one.invalid/docs'],
      ['http://three.invalid/docs', 'http://three.invalid/docs'],
    ]],
  ])('links each bare URL in %s', (markdown, links) => {
    const host = document.createElement('div')
    host.innerHTML = html(markdown)
    expect(Array.from(host.querySelectorAll('a'), link => [link.getAttribute('href'), link.textContent])).toEqual(links)
    expect(host.textContent).toBe(markdown)
  })

  // Decision 136's report: one link swallowed the text after it.
  it('ends a bare link where the library says, before what is not of it', () => {
    const host = document.createElement('div')
    host.innerHTML = html('https://www.sss.com(123)')
    expect(Array.from(host.querySelectorAll('a'), a => [a.getAttribute('href'), a.textContent])).toEqual([['https://www.sss.com', 'https://www.sss.com']])
    expect(host.textContent).toBe('https://www.sss.com(123)')
  })

  // The library's default: a URL needs its scheme; a name with a dot is not a link.
  it.each(['www.example.invalid/docs', 'see main.rs and README.md', 'example.com/docs'])('links nothing without a scheme in %s', text => {
    expect(html(text)).not.toContain('<a')
  })

  it('leaves a URL in code as written, and links an address', () => {
    const out = html('`https://example.invalid/a` and\n\n```\nhttps://example.invalid/b\n```\n\nwrite to a@example.invalid')
    expect(out).not.toContain('href="https://example.invalid/a"')
    expect(out).not.toContain('href="https://example.invalid/b"')
    expect(out).toContain('<a href="mailto:a@example.invalid" target="_blank" rel="noopener noreferrer">a@example.invalid</a>')
  })

  it('gives every code block its own "copy", of the block as written (decision 150)', async () => {
    const host = document.createElement('div')
    const root = createRoot(host)
    const copied: string[] = []
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (t: string) => void copied.push(t) }, configurable: true })
    try {
      // The last block ends in a blank line: a line break pasted into a shell runs the command.
      flushSync(() => root.render(<MarkdownView text={'```sh\nworkriver open --print\n```\n\ntext\n\n    indented <b>\n\n```\nrm -rf ~/x\n\n\n```\n'} />))
      const buttons = host.querySelectorAll('.md-code button')
      expect(buttons).toHaveLength(3)
      for (const b of buttons) (b as HTMLButtonElement).click()
      await new Promise(r => setTimeout(r, 0))
      expect(copied).toEqual(['workriver open --print', 'indented <b>', 'rm -rf ~/x'])
    } finally {
      root.unmount()
    }
  })

  it.each([
    ['https://日本/', 'https://%E6%97%A5%E6%9C%AC/'],
    ['https://日本.jp/', 'https://%E6%97%A5%E6%9C%AC.jp/'],
    ['https://www.日本.jp/', 'https://www.%E6%97%A5%E6%9C%AC.jp/'],
  ])('keeps the complete internationalized host in %s', (markdown, href) => {
    expect(html(markdown)).toContain(`<a href="${href}" target="_blank" rel="noopener noreferrer">${markdown}</a>`)
  })

  it.each([
    '[docs](https://example.invalid/日本)',
    '<https://example.invalid/日本>',
  ])('keeps the complete explicit link in %s', markdown => {
    expect(html(markdown)).toContain('href="https://example.invalid/%E6%97%A5%E6%9C%AC" target="_blank"')
  })

  it.each([
    'http://127.0.0.1:8000/u1/3?view=docs',
    'http://127.0.0.1:8000/u1/3#install',
    'http://127.0.0.1:8000/u1/3?view=docs#install',
  ])('keeps route-shaped references such as %s in a new tab', href => {
    expect(html(`[docs](${href})`)).toContain(`<a href="${href}" target="_blank" rel="noopener noreferrer">docs</a>`)
  })

  it.each([
    ['http://127.0.0.1:8000/u1/3?finding=P2-1', '/u1/3?finding=P2-1'],
    ['http://127.0.0.1:8000/u1/3。続き', '/u1/3'],
    [`[open](${location.origin}/u1/)`, '/u1'],
    ['[open](/i3)', '/i3'],
    ['[open](/u1/3/?finding=two+words)', '/u1/3?finding=two%20words'],
  ])('passes %s to the page on a plain click', (text, path) => {
    const before = location.href
    const entries = history.length
    const host = document.createElement('div')
    const root = createRoot(host)
    const destinations: string[] = []
    const navigate = (destination: string) => destinations.push(destination)
    try {
      flushSync(() => root.render(<NavigateContext.Provider value={navigate}><MarkdownView text={text} /></NavigateContext.Provider>))
      const link = host.querySelector('a')!
      let intercepted = false
      host.addEventListener('click', event => {
        intercepted = event.defaultPrevented
        event.preventDefault()
      })
      for (const keys of [{ metaKey: true }, { ctrlKey: true }, { shiftKey: true }, { altKey: true }, { button: 1 }]) {
        link.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...keys }))
        expect(intercepted).toBe(false)
      }
      expect(destinations).toEqual([])

      link.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }))
      expect(destinations).toEqual([path])
      expect(intercepted).toBe(true)
      expect(link.href).toBe(`${location.origin}${path}`)
      expect(link.target).toBe('')

      expect(history.length).toBe(entries)
      expect(location.href).toBe(before)
    } finally {
      root.unmount()
    }
  })

  it('never fetches an image: it becomes a link to where it points', () => {
    const out = html('![a chart](https://example.invalid/chart.png)\n\n![](https://example.invalid/b.png)\n\n![none]()')
    expect(out).not.toContain('<img')
    expect(out).toContain('<a href="https://example.invalid/chart.png" target="_blank" rel="noopener noreferrer">Image: a chart</a>')
    expect(out).toContain('Image: https://example.invalid/b.png</a>')
    expect(out).toContain('<span>Image: none</span>')
  })

  it("an image with no alt text is named by its address, drawn visible", () => {
    for (const text of ['![](https://example.invalid/a\u202Eb.png)', '![](<https://example.invalid/a\u202Eb.png>)']) {
      const host = document.createElement('div')
      host.innerHTML = html(text)
      expect(host.textContent, text).not.toContain('\u202E')
    }
  })

  it("turns the unit's file paths into buttons only when a file can be picked", () => {
    expect(html('See src/app/main.ts and `docs/a.md`.', () => {})).toMatch(/<button type="button" class="md-file">src\/app\/main\.ts<\/button>.*<button type="button" class="md-file"><code>docs\/a\.md<\/code><\/button>/)
    expect(html('See src/app/main.ts.')).not.toContain('<button')
  })

  it('draws a control or direction-format character as its symbol or code point, after the Markdown decoded it', () => {
    for (const text of ['left&#x202E;right', 'left\u202Eright', '`left\u202Eright`', '```\nleft\u202Eright\n```', '[left&#x202E;right](https://example.invalid/)', 'a\u001b[2J']) {
      const host = document.createElement('div')
      host.innerHTML = html(text)
      expect(host.textContent, text).not.toMatch(/[\u001b\u202E]/)
      expect(host.textContent, text).toMatch(/⟨U\+202E⟩|␛/)
    }
  })

  it('draws a link to the page itself (a footnote) or to an address it refused as its text', () => {
    const host = document.createElement('div')
    host.innerHTML = html('see[^1] and [bad](javascript:alert(1)) and [ok](https://example.invalid/)\n\n[^1]: the note')
    expect([...host.querySelectorAll('a')].map(a => a.getAttribute('href'))).toEqual(['https://example.invalid/'])
    expect(host.textContent).toContain('bad')
  })

  describe("the new page's links: the web's only, with a host (webLinks)", () => {
    const web = (text: string) => {
      const host = document.createElement('div')
      host.innerHTML = renderToStaticMarkup(<MarkdownView text={text} webLinks />)
      return host
    }
    it.each(['mailto:a@b.example?body=x', 'xmpp:a@b.example', 'irc://h.example/c', 'ircs://h.example/c', '/api/sign-out', '//h.example/x', '/u3/4', 'u3/4', 'https:', 'ftp://h.example/x'])('%s is drawn as its text, no link', href => {
      const host = web(`[t](${href})`)
      expect(host.querySelector('a')).toBeNull()
      expect(host.textContent).toBe('t')
    })
    it('an address with https: or http: and a host stays a link to a new tab, an old page\'s path at the loopback too', () => {
      const host = web('[a](https://a.example/x) [b](http://127.0.0.1:47820/u3/4) <https://c.example/>')
      expect([...host.querySelectorAll('a')].map(a => [a.getAttribute('href'), a.target, a.rel])).toEqual([
        ['https://a.example/x', '_blank', 'noopener noreferrer'],
        ['http://127.0.0.1:47820/u3/4', '_blank', 'noopener noreferrer'],
        ['https://c.example/', '_blank', 'noopener noreferrer'],
      ])
    })
    it('a bare e-mail address and an image pointing nowhere of the web are text', () => {
      const host = web('ask a@b.example\n\n![pic](/x.png)')
      expect(host.querySelector('a')).toBeNull()
      expect(host.textContent).toContain('a@b.example')
    })

    it.each([
      ['https:evil', ''],
      ['//h.example/x', ''],
      ['https:\\\\evil.example/x', ''],
      ['https://a.example\\x', ''],
      [' https://a.example/', ''],
      ['https://a.example/\t', ''],
      ['\u0001https://a.example/', ''],
      ['https://a.example/\u007f', ''],
      ['HTTPS://A.Example/X', 'https://a.example/X'],
      ['Http://a.example', 'http://a.example/'],
      ['https://user:pw@a.example/x', 'https://user:pw@a.example/x'],
      ['https://a.example/x?q=1#f', 'https://a.example/x?q=1#f'],
    ])('the transform, given %j as written, gives %j: an explicit http(s):// authority, the address it checked', (given, out) => {
      expect(webOnly(given)).toBe(out)
    })
    it('drawn: what Markdown hands the transform is checked the same, and the link is the address it checked', () => {
      const hrefs = (text: string) => [...web(text).querySelectorAll('a')].map(a => a.getAttribute('href'))
      expect(hrefs('[t](https:evil)')).toEqual([])
      expect(hrefs('[t](//h.example/x)')).toEqual([])
      expect(hrefs('[t](https:\\\\evil.example/x)')).toEqual([])
      expect(hrefs('[t](<https://a.example\\x>)')).toEqual([])
      expect(hrefs('[t](HTTPS://A.Example/X)')).toEqual(['https://a.example/X'])
      expect(hrefs('[t](https://user:pw@a.example/x)')).toEqual(['https://user:pw@a.example/x'])
    })

    it("a link or an image to a fragment of the page is text: it never opens the page itself", () => {
      const host = web('[t](#top) ![pic](#top)')
      expect(host.querySelector('a')).toBeNull()
      expect(host.textContent).toContain('pic')
    })

  })

  it('as written (an output): a mermaid block stays code; the rest is the one rendering', () => {
    const out = renderToStaticMarkup(<MarkdownView text={'<b>raw</b> <script>x()</script>\n\n```mermaid\ngraph TD; a-->b\n```\n\n[ok](https://example.invalid/)'} asWritten />)
    const host = document.createElement('div')
    host.innerHTML = out
    expect(host.querySelector('b, script, img')).toBeNull()
    expect(host.textContent).toContain('<b>raw</b>')
    expect(host.textContent).toContain('<script>x()</script>')
    expect(host.querySelector('pre code')?.textContent).toBe('graph TD; a-->b\n')
    expect(out).toContain('<a href="https://example.invalid/" target="_blank" rel="noopener noreferrer">ok</a>')
  })

  it('names the language of Chinese or Japanese content for its glyphs', () => {
    expect(html('用中文写的')).toMatch(/^<div class="md" lang="zh-CN">/)
    expect(html('ひらがなと漢字')).toMatch(/^<div class="md" lang="ja">/)
    expect(html('plain')).toMatch(/^<div class="md">/)
  })
})
