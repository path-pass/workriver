// Markdown an agent wrote, rendered: an attachment in the viewer, or (compact) a task's input,
// a delivery note, an answer; a conversation's message; an agent's output. Its text is
// untrusted: react-markdown builds React elements (never an HTML string), raw HTML in it is
// shown as its text, and so is what Markdown would leave out (`nothingLost`), every text it draws has its controls visible after the parse decoded it
// (visible.ts: `&#x202E;` is drawn `⟨U+202E⟩`), and links follow one rule: unsafe protocols are
// removed (its default urlTransform), a link to the page itself (a footnote's) or one so
// removed is its text, workriver's own open in place, and the others open in a new tab
// without access to this one. The new page's (`webLinks`) are the web's only: an http: or
// https: address with a host, opened in a new tab; any other is its text, and the old page's
// paths are not its own. Images are not fetched: each is a link to where it points.
// Bare links are found by one detector (links.ts), and every code block has "copy". A
// ```mermaid block is drawn as a diagram, shown only as an image (Diagram.tsx). An output
// (`asWritten`, page.md 5.3) differs in one thing only: a mermaid block stays code. Loaded only when one is shown (react-markdown with remark-gfm,
// about 50 kB gzip), so the main bundle does not carry it.
import { useContext, type ComponentProps } from 'react'
import Markdown, { type Components, type ExtraProps, type Options } from 'react-markdown'
import { contentLang, useT } from '@/i18n'
import { CopyButton } from '@/ui/CopyButton'
import { Diagram } from './diagram/Diagram'
import { bareLinks } from './links'
import { NavigateContext } from './navigation'
import { notProse } from './inProse'
import { SYNTAX } from './syntax'
import { visible } from './visible'

/** File paths in the text: the same pattern answers used before they were Markdown. */
const PATH = /[\w-]+(?:\/[\w.-]+)+\.\w+/g
const WHOLE_PATH = new RegExp(`^${PATH.source}$`)
/**
 * The new page's links (`webLinks`): an http: or https: address with a host, written with its
 * authority (`https://`, in any case), and the address it is once parsed, so the link is the
 * address that was checked (`https:evil` alone parses with a host, but resolves as a path
 * against the page). Any other (another scheme, a path of this origin, a scheme-relative
 * `//host`, a fragment of the page itself) is emptied, so it is drawn as its text, a link's
 * and an image's alike; so is one with a backslash, a space or a control anywhere, which the
 * URL parser would take or drop where the text shows otherwise.
 */
export function webOnly(url: string): string {
  // eslint-disable-next-line no-control-regex
  if (!/^https?:\/\//i.test(url) || /[\\\u0000-\u0020\u007f]/.test(url) || !URL.canParse(url)) return ''
  const u = new URL(url)
  return u.host !== '' ? u.href : ''
}

/** A link to a file of the unit, made by `filePaths`; never fetched. */
const FILE = '#file:'
const WORKRIVER_PATH = /^\/(?:[iu]\d+\/?|u\d+\/\d+\/?(?:\?finding=[^&#]+)?)$/
function workriverPath(href: string | undefined): string | undefined {
  if (!href || href.startsWith('#')) return
  let url: URL
  try { url = new URL(href, location.href) } catch { return }
  // The CLI prints a loopback URL even when the page is served at another origin.
  const loopback = url.protocol === 'http:' && url.hostname === '127.0.0.1'
  const path = url.pathname + url.search + url.hash
  if (!(url.origin === location.origin || loopback) || !WORKRIVER_PATH.test(path)) return
  const route = url.pathname.replace(/\/$/, '')
  const finding = url.searchParams.get('finding')
  return finding ? `${route}?finding=${encodeURIComponent(finding)}` : route
}

type MdNode = { type: string; value?: string; url?: string; title?: string | null; identifier?: string; lang?: string | null; meta?: string | null; align?: unknown[]; children?: MdNode[]; position?: { start: { offset?: number }; end?: { offset?: number } } }

/**
 * A remark plugin: who reads the text decides on it, so what Markdown reads and does not draw is
 * shown as it was written: a link's definition or a footnote that nothing refers to, that comes a
 * second time, or whose title no link shows; a link's or an image's title; the cells of a row past
 * its table's head; the words after a code block's language.
 */
function nothingLost() {
  return (tree: unknown, file: { value: unknown }) => {
    const source = String(file.value), named = new Set<string>()
    const key = (n: MdNode) => `${n.type.startsWith('footnote') ? '^' : ''}${n.identifier}`
    const refer = (n: MdNode) => {
      if (n.type.endsWith('Reference')) named.add(key(n))
      n.children?.forEach(refer)
    }
    const text = (value: string): MdNode => ({ type: 'text', value })
    const line = (value: string): MdNode => ({ type: 'paragraph', children: [text(value)] })
    const walk = (n: MdNode): MdNode[] => {
      if (n.type === 'definition' || n.type === 'footnoteDefinition') {
        // The first of a name is the one that is referred to.
        const used = named.delete(key(n))
        if (!used || n.title) {
          const written = line(source.slice(n.position?.start.offset, n.position?.end?.offset))
          return used ? [n, written] : [written]
        }
      }
      if (n.type === 'table') n.align = Array.from({ length: Math.max(...n.children!.map(r => r.children!.length)) }, (_, k) => n.align?.[k] ?? null)
      n.children = n.children?.flatMap(walk)
      if (n.type === 'code' && n.meta) return [line(`${n.lang} ${n.meta}`), n]
      return n.title && (n.type === 'link' || n.type === 'image') ? [n, text(` "${n.title}"`)] : [n]
    }
    refer(tree as MdNode)
    walk(tree as MdNode)
  }
}

/**
 * Bare links by one detector (links.ts): GFM's own literal links are undone into their text,
 * and every bare URL in text is found by `bareLinks`. A link written as a link (`[a](b)`,
 * `<b>`) is left as written; code is never touched.
 */
function bareUrls() {
  // A GFM literal link: its one text child starts where it starts (or neither has a position,
  // after GFM's text transform). A link written as one starts at its bracket.
  const literal = (n: MdNode) =>
    n.type === 'link' && n.children?.length === 1 && n.children[0]!.type === 'text' && n.position?.start.offset === n.children[0]!.position?.start.offset
  const walk = (node: MdNode) => {
    if (!node.children || notProse(node.type)) return
    const flat: MdNode[] = []
    for (const c of node.children) {
      const text = literal(c) ? { type: 'text', value: c.children![0]!.value } : c
      const last = flat[flat.length - 1]
      if (text.type === 'text' && last?.type === 'text') flat[flat.length - 1] = { type: 'text', value: (last.value ?? '') + (text.value ?? '') }
      else flat.push(text)
    }
    node.children = flat.flatMap(c => {
      if (c.type !== 'text') {
        walk(c)
        return [c]
      }
      const text = c.value ?? ''
      const out: MdNode[] = []
      let at = 0
      for (const f of bareLinks(text)) {
        if (f.start > at) out.push({ type: 'text', value: text.slice(at, f.start) })
        out.push({ type: 'link', url: f.url, children: [{ type: 'text', value: text.slice(f.start, f.end) }] })
        at = f.end
      }
      if (at < text.length) out.push({ type: 'text', value: text.slice(at) })
      return out
    })
  }
  return (tree: unknown) => walk(tree as MdNode)
}

/** A remark plugin: paths in text and in inline code become links that pick the file. */
function filePaths() {
  const link = (path: string, child: MdNode): MdNode => ({ type: 'link', url: FILE + path, children: [child] })
  const walk = (node: MdNode) => {
    if (!node.children || notProse(node.type)) return
    node.children = node.children.flatMap(c => {
      if (c.type === 'inlineCode' && WHOLE_PATH.test(c.value ?? '')) return [link(c.value!, c)]
      if (c.type !== 'text') { walk(c); return [c] }
      const text = c.value ?? '', out: MdNode[] = []
      let last = 0
      for (const m of text.matchAll(PATH)) {
        out.push({ type: 'text', value: text.slice(last, m.index) }, link(m[0], { type: 'text', value: m[0] }))
        last = m.index + m[0].length
      }
      return out.length ? [...out, { type: 'text', value: text.slice(last) }] : [c]
    })
  }
  return (tree: unknown) => walk(tree as MdNode)
}

type HastNode = { type: string; value?: string; properties?: Record<string, unknown>; children?: HastNode[] }

/**
 * A rehype plugin: every text drawn, once the parse has decoded its references (and raw HTML
 * shown as text, and an image's alt text), with its controls visible.
 */
function controlsVisible() {
  const walk = (n: HastNode) => {
    if ((n.type === 'text' || n.type === 'raw') && n.value !== undefined) n.value = visible(n.value)
    if (typeof n.properties?.alt === 'string') n.properties.alt = visible(n.properties.alt)
    n.children?.forEach(walk)
  }
  return (tree: unknown) => walk(tree as HastNode)
}

/** The text of a ```mermaid block, without the line break that ends it; of any other, nothing. */
function mermaidCode(node: ExtraProps['node']): string | undefined {
  const code = node?.children[0]
  if (node?.children.length !== 1 || code?.type !== 'element' || code.tagName !== 'code') return undefined
  const lang = code.properties.className
  if (!Array.isArray(lang) || !lang.includes('language-mermaid')) return undefined
  return code.children.map(c => (c.type === 'text' ? c.value : '')).join('').replace(/\n$/, '')
}

/**
 * The text of a code block, as written, with no line break at its end: pasted into a shell, a
 * line break would run the command before the user has looked at it (decision 150).
 */
function codeText(node: ExtraProps['node']): string {
  const text = (n: { type: string; value?: string; children?: unknown[] }): string => (n.type === 'text' ? (n.value ?? '') : (n.children ?? []).map(c => text(c as typeof n)).join(''))
  return (node?.children ?? []).map(c => text(c as { type: string })).join('').replace(/\n+$/, '')
}

/** A code block with "copy" (decision 150: a command only the user can run is written in one). */
function CodeBlock({ node, children }: ComponentProps<'pre'> & ExtraProps) {
  return (
    <div className="md-code">
      <pre>{children}</pre>
      <CopyButton text={codeText(node)} className="md-copy" />
    </div>
  )
}

/** A code block, or a mermaid block's diagram. Defined once, so a diagram drawn stays when the text re-renders. */
function Pre(props: ComponentProps<'pre'> & ExtraProps) {
  const code = mermaidCode(props.node)
  return code !== undefined ? <Diagram code={code} /> : <CodeBlock {...props} />
}

/** What a page adds to the rendering: remark plugins after the shared ones, and components (stable: defined once). */
export interface Extend {
  remarkPlugins: NonNullable<Options['remarkPlugins']>
  components: Components
}

/** `asWritten`: an agent's output (page.md 5.3), no diagram drawn. `webLinks`: the new page's links (webOnly). */
export default function MarkdownView({ text, compact = false, onFile, extend, asWritten = false, webLinks = false }: { text: string; compact?: boolean; onFile?: (path: string) => void; extend?: Extend; asWritten?: boolean; webLinks?: boolean }) {
  const { t } = useT()
  const navigate = useContext(NavigateContext)
  return (
    <div className={compact ? 'md md-sm' : 'md'} lang={contentLang(text)}>
      <Markdown
        remarkPlugins={[...SYNTAX, nothingLost, bareUrls, ...(onFile ? [filePaths] : []), ...(extend?.remarkPlugins ?? [])]}
        rehypePlugins={[controlsVisible]}
        {...(webLinks && { urlTransform: webOnly })}
        components={{
          ...extend?.components,
          pre: asWritten ? CodeBlock : Pre,
          a: ({ href, children }) => {
            if (onFile && href?.startsWith(FILE)) {
              return <button type="button" className="md-file" onClick={() => onFile(href.slice(FILE.length))}>{children}</button>
            }
            // The page itself (a footnote's) or an address the urlTransform removed: its text.
            if (!href || href.startsWith('#')) return <span>{children}</span>
            const path = webLinks ? undefined : workriverPath(href)
            if (!path) return <a href={href} target="_blank" rel="noopener noreferrer">{children}</a>
            return <a href={path} onClick={event => {
              if (!navigate || event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
              event.preventDefault()
              navigate(path)
            }}>{children}</a>
          },
          img: ({ src, alt }) => {
            const where = typeof src === 'string' ? src : ''
            const label = t('attach.mdImage', { name: alt || visible(where) })
            return where ? <a href={where} target="_blank" rel="noopener noreferrer">{label}</a> : <span>{label}</span>
          },
        }}
      >
        {text}
      </Markdown>
    </div>
  )
}
