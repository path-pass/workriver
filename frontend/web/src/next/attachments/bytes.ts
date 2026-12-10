// A stored file's bytes on the page (page.md 14.1 `attachments/{id}`, the P2b rule). The page
// fetches them with its own credential and holds them: a `blob:` URL has the page's origin and
// none of the route's headers, so nothing made from them may run as a document.
//
// - A picture is shown only in `<img>` (an SVG there runs nothing): its blob alone has the
//   stored type, and only `picture` makes one.
// - A text kind is decoded here and drawn by the page as text.
// - Anything downloaded is a blob of `application/octet-stream` with `download`.
// - Never a tab, a frame or a new window made from a blob.
import * as calls from '../api/calls'
import type { Attachment } from '../api/types'

export type Kind = 'image' | 'markdown' | 'text'

/** The most of a text file shown: Markdown takes about 1 s per 256 kB to render (measured with
 *  react-markdown for the old page's viewer), plain text is cheap. */
export const CAP = { markdown: 256 * 1024, text: 1024 * 1024 }

const MD = /\.(md|markdown|mdown|mkd)$/i
const TEXT = /\.(txt|text|log|out|json|jsonl|ndjson|ya?ml|toml|ini|cfg|conf|csv|tsv|xml|diff|patch|sql|sh|env)$/i

/** How a file is shown on the page; null: it is only downloaded. */
export function kindOf(a: Attachment): Kind | null {
  if (a.mime.startsWith('image/')) return 'image'
  if (a.mime === 'text/markdown' || MD.test(a.name)) return 'markdown'
  if (a.mime.startsWith('text/') || /^application\/(.+\+)?(json|xml|yaml|x-ndjson)$/.test(a.mime) || TEXT.test(a.name)) return 'text'
  return null
}

/** A picture's URL for `<img>` alone; the caller revokes it. */
export async function picture(a: Attachment): Promise<string> {
  return URL.createObjectURL(new Blob([await calls.attachment(a.id)], { type: a.mime }))
}

/** The first `cap` bytes as text (UTF-8, a bad sequence replaced), and the whole size. */
export async function text(a: Attachment, cap: number): Promise<{ text: string; size: number }> {
  const bytes = await calls.attachment(a.id)
  return { text: new TextDecoder().decode(bytes.slice(0, cap)), size: bytes.byteLength }
}

/** Downloads the file under its name, as bytes no browser opens. */
export async function download(a: Attachment): Promise<void> {
  const url = URL.createObjectURL(new Blob([await calls.attachment(a.id)], { type: 'application/octet-stream' }))
  const link = document.createElement('a')
  link.href = url
  link.download = a.name
  link.click()
  // The download has taken the URL once the click's task is over.
  setTimeout(() => URL.revokeObjectURL(url), 0)
}
