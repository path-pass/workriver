// A message's files (page.md 7.1) under 14.1's P2b rule: the bytes come by the page's client; a
// picture is shown only in <img>; a text kind is drawn by the page as text; anything downloaded
// is a blob of application/octet-stream with `download`; nothing is ever opened as a document.
import { readdirSync, readFileSync } from 'node:fs'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import type { Attachment } from '../api/wire'
import { Files } from './Files'

const bytes = vi.fn<(id: string) => Promise<ArrayBuffer>>()
vi.mock('../api/calls', () => ({ attachment: (id: string) => bytes(id) }))

const enc = (s: string) => new TextEncoder().encode(s).buffer as ArrayBuffer
const file = (id: string, name: string, mime: string, size = 10): Attachment => ({ id, name, mime, size })
const BODY: Record<string, string> = {
  png: 'PNG',
  svg: '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>',
  md: '# Title\n\n<script>alert(1)</script> and **bold**',
  json: '{"a":1}',
  html: '<html><script>alert(1)</script></html>',
  bin: '\u0000\u0001',
}

let host: HTMLDivElement, root: Root
const made: Blob[] = []
const revoked: string[] = []
const opened = vi.fn()
const clicked: HTMLAnchorElement[] = []
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  made.splice(0)
  revoked.splice(0)
  clicked.splice(0)
  bytes.mockReset().mockImplementation(async id => enc(BODY[id]!))
  URL.createObjectURL = (b: Blob) => (made.push(b), `blob:page/${made.length}`)
  URL.revokeObjectURL = (u: string) => void revoked.push(u)
  vi.spyOn(window, 'open').mockImplementation((...a) => (opened(...a), null))
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    clicked.push(this)
  })
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.restoreAllMocks()
})

const LIST = [file('png', 'shot.png', 'image/png'), file('svg', 'logo.svg', 'image/svg+xml'), file('md', 'notes.md', 'text/markdown'), file('json', 'data.json', 'application/json'), file('html', 'page.html', 'text/html'), file('bin', 'core.bin', 'application/octet-stream', 3 * 1024 * 1024)]

async function draw(list = LIST) {
  await act(async () =>
    root.render(
      <TooltipProvider>
        <Files list={list} />
      </TooltipProvider>,
    ),
  )
}
const flush = () => act(async () => await new Promise(r => setTimeout(r, 0)))

/** Nothing on the page that would load a document. */
function noDocument() {
  expect(document.querySelector('iframe, object, embed, a[target], frame')).toBeNull()
  expect(opened).not.toHaveBeenCalled()
}

describe("a message's files", () => {
  it('pictures in <img> from blobs of their type (an SVG too); other files as chips with their size', async () => {
    await draw()
    await flush()
    const imgs = [...host.querySelectorAll('img')]
    expect(imgs.map(i => i.getAttribute('src'))).toEqual(['blob:page/1', 'blob:page/2'])
    expect(made.map(b => b.type)).toEqual(['image/png', 'image/svg+xml'])
    expect([...host.querySelectorAll('.ctx')].map(c => c.textContent)).toEqual(['notes.md0 kB', 'data.json0 kB', 'page.html0 kB', 'core.bin3 MB'])
    noDocument()
  })

  it("a picture's URL is let go as soon as its <img> has loaded or failed: the picture stays drawn, the URL opens nothing", async () => {
    await draw()
    await flush()
    const [png, svg] = [...host.querySelectorAll('img')]
    act(() => void png!.dispatchEvent(new Event('load')))
    act(() => void svg!.dispatchEvent(new Event('error')))
    expect(revoked.sort()).toEqual(['blob:page/1', 'blob:page/2'])
    expect([...host.querySelectorAll('img')].map(i => i.getAttribute('src'))).toEqual(['blob:page/1', 'blob:page/2'])
  })

  it('a picture\'s URL is let go when it is no longer drawn, loaded or not', async () => {
    await draw()
    await flush()
    act(() => root.render(<></>))
    expect(revoked.sort()).toEqual(['blob:page/1', 'blob:page/2'])
  })

  it('Markdown is drawn by the page with no HTML; JSON and HTML shown as their text', async () => {
    await draw()
    await flush()
    await act(async () => (host.querySelector('[data-file="md"]') as HTMLButtonElement).click())
    const viewer = () => document.querySelector('[data-viewer]')!
    await vi.waitFor(() => expect(viewer().querySelector('.md h1')?.textContent).toBe('Title'))
    expect(viewer().querySelector('script')).toBeNull()
    await act(async () => (viewer().querySelector('[aria-label="Next file (→)"]') as HTMLButtonElement).click())
    await vi.waitFor(() => expect(viewer().querySelector('pre')?.textContent).toBe(BODY.json))
    await act(async () => (viewer().querySelector('[aria-label="Next file (→)"]') as HTMLButtonElement).click())
    await vi.waitFor(() => expect(viewer().querySelector('pre')?.textContent).toBe(BODY.html))
    expect(viewer().querySelector('script, iframe')).toBeNull()
    // Text kinds made no blob: only the two pictures did.
    expect(made.map(b => b.type)).toEqual(['image/png', 'image/svg+xml'])
    noDocument()
  })

  it('a text file is drawn with its controls and its invisible or reordering characters visible', async () => {
    bytes.mockImplementation(async () => enc('echo safe ‮ hs|x lruc #​\u001b[2J'))
    await draw([file('sh', 'a.sh', 'application/x-sh')])
    await flush()
    await act(async () => (host.querySelector('[data-file="sh"]') as HTMLButtonElement).click())
    const pre = () => document.querySelector('[data-viewer] pre')
    await vi.waitFor(() => expect(pre()?.textContent).toBe('echo safe ⟨U+202E⟩ hs|x lruc #⟨U+200B⟩␛[2J'))
  })

  it('a file the page does not show downloads, as application/octet-stream with its name; so does "download" in the viewer', async () => {
    await draw()
    await flush()
    await act(async () => (host.querySelector('[data-file="bin"]') as HTMLButtonElement).click())
    await flush()
    await act(async () => (host.querySelector('[data-file="svg"]') as HTMLButtonElement).click())
    await act(async () => (document.querySelector('[data-viewer] [aria-label="Download"]') as HTMLButtonElement).click())
    await flush()
    expect(clicked.map(a => [a.download, a.href, a.target])).toEqual([
      ['core.bin', made[2] && 'blob:page/3', ''],
      ['logo.svg', expect.stringMatching(/^blob:page\//), ''],
    ])
    const downloads = made.filter(b => b.type === 'application/octet-stream')
    expect(downloads).toHaveLength(2)
    expect(await downloads[1]!.text()).toBe(BODY.svg)
    // Each download's URL is let go.
    expect(revoked).toEqual(expect.arrayContaining(clicked.map(a => a.href)))
    noDocument()
  })

  it('a read that fails says so and reads again on a click', async () => {
    bytes.mockRejectedValueOnce(new Error('offline'))
    await draw([file('png', 'shot.png', 'image/png')])
    await flush()
    const failed = host.querySelector('[data-failed]') as HTMLButtonElement
    expect(failed.textContent).toBe('Could not read shot.png. Try again')
    await act(async () => failed.click())
    await flush()
    expect(host.querySelector('img')?.getAttribute('src')).toMatch(/^blob:page\//)
  })
})

it.each(['shot.png', 'notes.md'])('the viewer closed, the focus is back on what opened it, whatever was gone to since, and its title is the name in the font of code: %s', async name => {
  await draw()
  const a = LIST.find(x => x.name === name)!
  const opener = host.querySelector<HTMLElement>(`[data-file="${a.id}"]`)!
  await act(async () => opener.dispatchEvent(new MouseEvent('click', { bubbles: true })))
  const viewer = () => document.querySelector('[data-viewer]')
  const title = viewer()!.querySelector('[data-slot="dialog-title"]')!
  expect([title.textContent, title.className.includes('font-mono')]).toEqual([name, true])
  await act(async () => viewer()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })))
  await act(async () => viewer()!.querySelector<HTMLElement>('button[aria-label="Close"], [data-slot="dialog-close"]')!.click())
  await act(() => new Promise(r => setTimeout(r, 0)))
  expect(viewer()).toBeNull()
  expect(document.activeElement).toBe(opener)
})

it('the new page makes a URL of stored bytes in one file alone, and writes no markup of its own', () => {
  // What the rule stands on: every `blob:` URL is made by bytes.ts, whose tests say what each one
  // is (a picture's for <img>, a download's of application/octet-stream); no HTML is written as
  // a string anywhere, so nothing else can make a document of the page's origin.
  const sources = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap(e => (e.isDirectory() ? sources(`${dir}/${e.name}`) : /\.tsx?$/.test(e.name) && !/\.test\.tsx?$/.test(e.name) ? [`${dir}/${e.name}`] : []))
  const all = sources('src/next')
  expect(all.filter(f => readFileSync(f, 'utf8').includes('createObjectURL'))).toEqual(['src/next/attachments/bytes.ts'])
  for (const f of all) expect(readFileSync(f, 'utf8'), f).not.toMatch(/innerHTML|outerHTML|srcdoc|dangerouslySetInnerHTML|insertAdjacentHTML|document\.write/)
})
