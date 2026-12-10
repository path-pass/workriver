// An output's rows as the page draws them (page.md 5.3's second table): one block per row, but
// the rows of one item: a message's deltas joined into one growing block (a whole `message` of
// that item is its text), a tool's `started` and `completed` one block. `frame` rows are not
// drawn. A row too large for a page, or one that cannot be read, is a block of its own.
import type { OutputItem, OutputKind } from '../../api/types'

type Read = Extract<OutputItem, { body: Record<string, unknown> }>
type Large = Extract<OutputItem, { large: unknown }>
/** A row drawn on its own line: every kind but an item's (a message's, a tool's) and a frame. */
export type OwnRow = Read & { kind: Exclude<OutputKind, 'message' | 'delta' | 'tool' | 'frame'> }

export type Block =
  | { kind: 'text'; from: number; item: string; text: string; raw: number | null }
  | { kind: 'tool'; from: number; item: string; started: Read | null; last: Read; raw: number }
  | { kind: 'row'; from: number; row: OwnRow }
  | { kind: 'large'; from: number; row: Large }
  | { kind: 'unreadable'; from: number }

const str = (v: unknown): string => (typeof v === 'string' ? v : '')

/** The blocks of `items` (one file's rows, oldest first). */
export function blocks(items: OutputItem[]): Block[] {
  const out: Block[] = []
  // The block of each item a message or a tool is about, by kind: rows of one item join it.
  const texts = new Map<string, Extract<Block, { kind: 'text' }>>()
  const tools = new Map<string, Extract<Block, { kind: 'tool' }>>()
  for (const x of items) {
    const from = x.seq
    if ('unreadable' in x) {
      out.push({ kind: 'unreadable', from })
      continue
    }
    if ('large' in x) {
      out.push({ kind: 'large', from, row: x })
      continue
    }
    const item = str(x.body.item)
    switch (x.kind) {
      case 'frame':
        continue
      case 'delta':
      case 'message': {
        const was = item ? texts.get(item) : undefined
        const text = str(x.body.text)
        if (was) {
          // A delta adds what came since; a whole message is the item's text. A delta row has no frame of its own (decision 99).
          was.text = x.kind === 'delta' ? was.text + text : text
          if (x.kind === 'message') was.raw = x.seq
          continue
        }
        const b = { kind: 'text' as const, from, item, text, raw: x.kind === 'message' ? x.seq : null }
        if (item) texts.set(item, b)
        out.push(b)
        continue
      }
      case 'tool': {
        const was = item ? tools.get(item) : undefined
        if (was) {
          was.last = x
          was.raw = x.seq
          continue
        }
        const b = { kind: 'tool' as const, from, item, started: x.body.phase === 'started' ? x : null, last: x, raw: x.seq }
        if (item) tools.set(item, b)
        out.push(b)
        continue
      }
      default:
        out.push({ kind: 'row', from, row: x as OwnRow })
    }
  }
  return out
}

/** The message a prompt came from, by its delivery's id (`prompt:<message>/agent:<agent>`). */
export function promptMessage(id: unknown): string | null {
  return typeof id === 'string' ? (/^prompt:([^/]+)\//.exec(id)?.[1] ?? null) : null
}
