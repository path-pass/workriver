// One block per record (page.md 5.3), except frames and deltas. A tool's start and
// result stay where recorded. Live replies and tool parts follow the newest row until
// their whole record arrives. Thinking stays folded where it began.
import type { OutputItem } from '../../api/wire'
import { outputRead, type DeltaOf, type OutputKind, type OutputRead, type OutputRow } from '../../api/harness'

type Read = OutputRead
type Large = Extract<OutputItem, { large: unknown }>
/** A row drawn on its own line: every kind but an item's (a message's, a reasoning's, a tool's) and a frame. */
export type OwnRow = Read & { kind: Exclude<OutputKind, 'message' | 'delta' | 'reasoning' | 'tool' | 'frame'> }

/** An agent's text (a message, Markdown) or its thinking (folded): its deltas joined, or its whole row. */
type Source = { file: string; generation: number; first: number }
type Text = Source & { kind: 'text' | 'thinking'; id: string; from: number; text: string; raw: number | null }
/** A start carries input, a result carries output. A result can arrive without a title. */
type Tool = Source & {
  kind: 'tool'; id: string; from: number; raw: number | null
  row: Read | null; start: Read | null; text: string; diff: string
  state: 'started' | 'running' | 'noEnd' | 'completed' | 'input' | 'output'
}

export type Block = Source & (
  | Text
  | Tool
  | { kind: 'row'; from: number; row: OwnRow }
  /** A row whose body is of another shape, of any kind: drawn as it came (wire.md 3). */
  | { kind: 'came'; from: number; row: OutputRow }
  | { kind: 'large'; from: number; row: Large }
  | { kind: 'unreadable'; from: number })

export const blockId = (b: Block): string => `${b.file}/${b.generation}/${b.first}/${'id' in b ? b.id : b.kind}`
const source = (r: OutputItem): Source => ({ file: r.file, generation: r.generation, first: r.seq })

const str = (v: unknown): string => (typeof v === 'string' ? v : '')

/** A turn of one start. */
const turnOf = (x: Read) => `${x.file}/${x.generation}/${x.turn}`

/** The blocks of `items` (all starts, oldest first). */
export function blocks(items: OutputItem[], newest = true, beginnings?: ReadonlyMap<string, number>): Block[] {
  const out: Block[] = []
  const thinking = new Map<string, Text>()
  const starts = new Map<string, Tool>()
  const live = new Map<string, { turn: number; block: Text | Tool }>()
  let generation: number | undefined
  function flush(turn?: number) {
    for (const [key, start] of starts) {
      if (turn !== undefined && start.row?.turn !== turn) continue
      start.state = 'noEnd'
      starts.delete(key)
    }
    for (const [id, part] of live) {
      if (turn !== undefined && part.turn !== turn) continue
      out.push(part.block)
      live.delete(id)
    }
  }
  const tool = (x: Read, key: string, part: 'input' | 'output'): Tool => ({
    ...source(x), kind: 'tool', id: `${part}:${key}`, from: x.seq, raw: null,
    start: starts.get(key)?.row ?? null, row: null, text: '', diff: '', state: part,
  })
  for (const row of items) {
    const from = row.seq
    const at = source(row)
    // Rows are in generation order. A killed sidecar can leave its last turn without an end.
    if (generation !== row.generation) {
      flush()
      generation = row.generation
    }
    if ('unreadable' in row) {
      out.push({ ...at, kind: 'unreadable', from })
      continue
    }
    if ('large' in row) {
      out.push({ ...at, kind: 'large', from, row })
      continue
    }
    if (row.kind === 'frame') continue
    const x = outputRead(row)
    // A body of another shape: as it came, before any kind reads a field of it.
    if (x === null) {
      out.push({ ...at, kind: 'came', from, row })
      continue
    }
    const item = str(x.fields.item)
    // An item's rows join only within their turn; a row that names no item is a block of its own.
    const key = item ? `${turnOf(x)}/${item}` : `seq:${x.file}/${x.generation}/${x.seq}`
    switch (x.kind) {
      case 'delta':
      case 'message':
      case 'reasoning': {
        const of = x.kind === 'delta' ? x.fields.of as DeltaOf : x.kind
        const piece = str(x.fields.text)
        const id = `${of}:${key}`
        switch (of) {
          case 'input':
          case 'output':
          case 'message': {
            if (x.kind === 'message') {
              out.push({ ...at, kind: 'text', id, first: live.get(id)?.block.first ?? from, from: live.get(id)?.block.from ?? from, text: piece, raw: from })
              live.delete(id)
            } else {
              let b = live.get(id)?.block
              if (!b) {
                b = of === 'message' ? { ...at, kind: 'text', id, from, text: '', raw: null } : tool(x, key, of)
                live.set(id, { turn: x.turn, block: b })
              }
              b.text += piece
            }
            continue
          }
          case 'reasoning': {
            let b = thinking.get(id)
            if (!b) {
              b = { ...at, first: beginnings?.get(id) ?? from, kind: 'thinking', id, from, text: '', raw: null }
              thinking.set(id, b)
              out.push(b)
            }
            if (x.kind === 'delta') b.text += piece
            else {
              b.text = piece
              b.raw = from
            }
            continue
          }
          default:
            return notOurs(of, x.seq)
        }
      }
      case 'tool': {
        const done = x.fields.phase === 'completed'
        const b = tool(x, key, done ? 'output' : 'input')
        b.first = live.get(b.id)?.block.first ?? from
        b.text = live.get(b.id)?.block.text ?? ''
        live.delete(b.id)
        b.row = x
        b.raw = from
        b.diff = str(x.fields.diff)
        if (done) {
          b.state = 'completed'
          const start = starts.get(key)
          if (start) {
            start.state = 'started'
            // The result takes the patch even when only the start supplied it.
            b.diff ||= start.diff
            start.diff = ''
          }
          starts.delete(key)
        } else {
          b.state = newest ? 'running' : 'started'
          starts.set(key, b)
        }
        out.push(b)
        continue
      }
      case 'turn':
        if (x.fields.phase === 'ended') flush(x.turn)
        out.push({ ...at, kind: 'row', from, row: x as OwnRow })
        continue
      default:
        out.push({ ...at, kind: 'row', from, row: x as OwnRow })
    }
  }
  if (newest) for (const part of live.values()) out.push(part.block)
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
