// A stored file's bytes on the page (page.md 14.1 `attachments/{id}`, the P2b rule). The page
// fetches them with its own credential and holds them: a `blob:` URL has the page's origin and
// none of the route's headers, so nothing made from them may run as a document.
//
// - A picture is shown only in `<img>` (an SVG there runs nothing): its blob alone has the
//   stored type, and only `picture` makes one.
// - A text kind is decoded here and drawn by the page as text.
// - Anything downloaded is a blob of `application/octet-stream` with `download`.
// - Never a tab, a frame or a new window made from a blob.
import { visible } from '@/content/visible'
import * as calls from '../api/calls'
import type { Attachment } from '../api/wire'

/** A file of this page that is not sent yet: shown as a stored one, its bytes its own. */
export type Local = Attachment & { file: File }

let made = 0
/** `file` with an id of this page alone. */
export const local = (file: File): Local => ({ id: `here-${++made}`, name: file.name, mime: file.type || 'application/octet-stream', size: file.size, file })

const read = (a: Attachment | Local): Promise<ArrayBuffer> => ('file' in a ? a.file.arrayBuffer() : calls.attachment(a.id))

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
  return URL.createObjectURL(new Blob([await read(a)], { type: a.mime }))
}

/** The first `cap` bytes as text (UTF-8, a bad sequence replaced), and the whole size. */
export async function text(a: Attachment, cap: number): Promise<{ text: string; size: number }> {
  const bytes = await read(a)
  return { text: new TextDecoder().decode(bytes.slice(0, cap)), size: bytes.byteLength }
}

/** Downloads the file under its name as the page shows it, as bytes no browser opens: a name whose end is turned round is not saved as what it looks like. */
export async function download(a: Attachment): Promise<void> {
  const url = URL.createObjectURL(new Blob([await read(a)], { type: 'application/octet-stream' }))
  const link = document.createElement('a')
  link.href = url
  link.download = visible(a.name)
  link.click()
  // The download has taken the URL once the click's task is over.
  setTimeout(() => URL.revokeObjectURL(url), 0)
}
