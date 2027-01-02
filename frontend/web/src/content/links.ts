// Bare links in text (decisions 136, 147): the library linkify-it says where a bare URL starts
// and ends (a URL with a scheme, and an e-mail address); the CJK
// rule stays ours, on top of it: a link ends where Chinese or Japanese prose begins after its
// host, and the earlier of the two ends is taken. No URL pattern of our own. Rendered
// Markdown (Markdown.tsx) and the input box (proseSpans.ts) use this one detector.
import { LinkifyIt } from 'linkify-it'

// The web's schemes and addresses only: no `ftp:` (the renderer empties a link it does not
// allow), no scheme-relative `//host` (a URL needs its scheme), and no word shaped like a host
// (`main.rs`, `README.md`): `fuzzyLink` off, as 6.x has it by default, said here so that no
// version's default changes it.
const linkify = new LinkifyIt({ fuzzyLink: false }).add('ftp:', null).add('//', null)

/** Where CJK prose begins: a Han, Hiragana or Katakana character, or CJK punctuation. */
const CJK_BOUNDARY = /[—‘’“”…\p{Script=Han}\p{Script_Extensions=Hiragana}\p{Script_Extensions=Katakana}\u3000-\u303f\uff01-\uff0f\uff1a-\uff20\uff3b-\uff40\uff5b-\uff65]/u
// The CJK rule leaves a link's host whole: its labels can be internationalized, and an ASCII
// final label can run into CJK prose.
const HOST_PREFIX = /^(?:https?:\/\/)?(?:[\p{L}\p{M}\p{N}-]+\.)*(?:[a-z0-9-]+|(?=\P{ASCII})[\p{L}\p{M}\p{N}-]+)/iu

/** A bare link found in a text: `text.slice(start, end)` shown, `url` its address. */
export interface Found {
  start: number
  end: number
  url: string
}

/** The length of `link` the CJK rule keeps. */
function cjkEnd(link: string): number {
  const host = link.match(HOST_PREFIX)?.[0].length ?? 0
  const at = link.slice(host).search(CJK_BOUNDARY)
  return at === -1 ? link.length : host + at
}

/**
 * Every bare link in `text`, in order. Each ends at the earlier of the library's end and the
 * CJK rule's; what the CJK rule cuts off is text again, and the library is asked of it anew.
 */
export function bareLinks(text: string): Found[] {
  const out: Found[] = []
  let from = 0
  while (from < text.length) {
    const m = linkify.match(text.slice(from))?.[0]
    if (!m) break
    const kept = cjkEnd(m.raw)
    const start = from + m.index
    // The address follows the text shown: what was cut off is cut off the address too.
    out.push({ start, end: start + kept, url: m.url.slice(0, m.url.length - (m.raw.length - kept)) })
    from = start + kept
  }
  return out
}
