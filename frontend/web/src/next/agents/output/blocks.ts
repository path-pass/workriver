// An output's rows as the page draws them (page.md 5.3's second table): one block per row, but
// the rows of one item: a message's deltas joined into one growing block (a whole `message` of
// that item is its text), a reasoning's likewise (folded), a tool's `started` and `completed`
// one block with its streamed input and output. A delta joins the block, and the part of it,
// its text is a piece of (sidecar.md 4.3: `of`). An item is the harness's own name, never taken to be unique beyond its
// turn: a block is one item of one turn of one start. `frame` rows are not drawn. A row too
// large for a page, or one that cannot be read, is a block of its own; so is one whose body is
// no object, drawn as it came.
import type { OutputItem } from '../../api/wire'
import { outputRead, type DeltaOf, type OutputKind, type OutputRead, type OutputRow } from '../../api/harness'

type Read = OutputRead
type Large = Extract<OutputItem, { large: unknown }>
/** A row drawn on its own line: every kind but an item's (a message's, a reasoning's, a tool's) and a frame. */
export type OwnRow = Read & { kind: Exclude<OutputKind, 'message' | 'delta' | 'reasoning' | 'tool' | 'frame'> }

/** An agent's text (a message, Markdown) or its thinking (folded): its deltas joined, or its whole row. */
type Text = { kind: 'text' | 'thinking'; id: string; from: number; text: string; raw: number | null }
/** A tool's item: its first and last rows, its input and output as they streamed, its turn, and whether that turn is still open. */
type Tool = { kind: 'tool'; id: string; from: number; started: Read | null; last: Read | null; streamed: { input: string; output: string }; raw: number | null; turn: string; open: boolean }

export type Block =
  | Text
  | Tool
  | { kind: 'row'; from: number; row: OwnRow }
  /** A row whose body is of another shape, of any kind: drawn as it came (wire.md 3). */
  | { kind: 'came'; from: number; row: OutputRow }
  | { kind: 'large'; from: number; row: Large }
  | { kind: 'unreadable'; from: number }

export const blockId = (b: Block): string => 'id' in b ? b.id : `seq:${b.from}`

const str = (v: unknown): string => (typeof v === 'string' ? v : '')

/** A turn of one start. */
const turnOf = (x: Read) => `${x.generation}/${x.turn}`

/** The blocks of `items` (one file's rows, oldest first). */
export function blocks(items: OutputItem[]): Block[] {
  const out: Block[] = []
  // The block of each item of a turn, by the kind of its rows: rows of one item join it.
  const texts = new Map<string, Text>()
  const tools = new Map<string, Tool>()
  const ended = new Set<string>()
  const text = (x: Read, kind: Text['kind'], key: string): Text => {
    const id = `${kind}:${key}`
    let b = texts.get(id)
    if (!b) {
      b = { kind, id, from: x.seq, text: '', raw: null }
      texts.set(id, b)
      out.push(b)
    }
    return b
  }
  const tool = (x: Read, key: string) => {
    const id = `tool:${key}`
    let b = tools.get(id)
    if (!b) {
      b = { kind: 'tool', id, from: x.seq, started: null, last: null, streamed: { input: '', output: '' }, raw: null, open: true, turn: turnOf(x) }
      tools.set(id, b)
      out.push(b)
    }
    return b
  }
  for (const row of items) {
    const from = row.seq
    if ('unreadable' in row) {
      out.push({ kind: 'unreadable', from })
      continue
    }
    if ('large' in row) {
      out.push({ kind: 'large', from, row })
      continue
    }
    if (row.kind === 'frame') continue
    const x = outputRead(row)
    // A body of another shape: as it came, before any kind reads a field of it.
    if (x === null) {
      out.push({ kind: 'came', from, row })
      continue
    }
    const item = str(x.fields.item)
    // An item's rows join only within their turn; a row that names no item is a block of its own.
    const key = item ? `${turnOf(x)}/${item}` : `seq:${x.seq}`
    switch (x.kind) {
      case 'delta': {
        // A delta adds what came since; it has no frame of its own (decision 99).
        const of = x.fields.of as DeltaOf
        switch (of) {
          case 'input':
          case 'output':
            tool(x, key).streamed[of] += str(x.fields.text)
            continue
          case 'message':
            text(x, 'text', key).text += str(x.fields.text)
            continue
          case 'reasoning':
            text(x, 'thinking', key).text += str(x.fields.text)
            continue
          default:
            return notOurs(of, x.seq)
        }
      }
      case 'message':
      case 'reasoning': {
        // A whole row is the item's text.
        const b = text(x, x.kind === 'message' ? 'text' : 'thinking', key)
        b.text = str(x.fields.text)
        b.raw = x.seq
        continue
      }
      case 'tool': {
        const b = tool(x, key)
        if (b.started === null && x.fields.phase === 'started') b.started = x
        b.last = x
        b.raw = x.seq
        continue
      }
      case 'turn':
        if (x.fields.phase === 'ended') ended.add(turnOf(x))
        out.push({ kind: 'row', from, row: x as OwnRow })
        continue
      default:
        out.push({ kind: 'row', from, row: x as OwnRow })
    }
  }
  // A tool runs while its turn is open: one whose turn ended without its end does not.
  for (const b of tools.values()) b.open = !ended.has(b.turn)
  return out
}

/** A delta of no `of` of the four: our own record broken, which fails at once (no tolerant branch). */
function notOurs(of: never, seq: number): never {
  throw new Error(`the output's row ${seq} is a delta of ${JSON.stringify(of) ?? 'nothing'}: our own record has four (sidecar.md 4.3 \`of\`)`)
}

/** The message a prompt came from, by its delivery's id (`prompt:<message>/agent:<agent>`). */
export function promptMessage(id: unknown): string | null {
  return typeof id === 'string' ? (/^prompt:([^/]+)\//.exec(id)?.[1] ?? null) : null
}
