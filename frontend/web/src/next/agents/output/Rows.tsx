// An output's blocks as page.md 5.3's second table draws them. Every text of a row is the
// harness's: text nodes only, with its controls visible (text.tsx), never markup. A code of the
// harness's the dictionary does not know (a tool's kind, how a turn ended) is drawn as the code.
import { useMemo, useState } from 'react'
import { hasText } from '@/i18n/next'
import { cn } from '@/lib/utils'
import * as calls from '../../api/calls'
import type { OutputItem } from '../../api/wire'
import type { OutputRead, OutputRow } from '../../api/harness'
import { RefusalLine, useRefusalWords } from '../../app/frames'
import { useOpening } from '../../app/openMessage'
import { TONE } from '../../app/roles'
import type { Opened } from '../../chat/opened'
import { useMinute } from '../../lib/clock'
import { useAgentsText, useSince } from '../text'
import { blockId, promptMessage, type Block, type OwnRow } from './blocks'
import { Diff } from './Diff'
import { visible } from '@/content/visible'
import { Folded, FoldRow, Plain, Prose, useBytes } from './text'

type Read = OutputRead

const str = (v: unknown): string => (typeof v === 'string' ? v : '')
/** A harness's text as it is drawn: its controls visible. */
const shownText = (v: unknown): string => visible(str(v))
const num = (v: unknown): number | null => (typeof v === 'number' ? v : null)

/** How many lines of a tool's output are shown before "show all". */
const OUTPUT_LINES = 12

export interface RowsProps {
  agent: string
  /** Opens a message in the conversation; refused when it cannot. */
  onMessage: (message: string) => Promise<void>
}

export function BlockRow({ b, opened, agent, onMessage }: { b: Block; opened?: Opened } & RowsProps) {
  const id = blockId(b)
  const row = useMemo(() => opened ? { opened, id } : null, [opened, id])
  const body = (() => {
    switch (b.kind) {
      case 'text':
        return <Prose text={b.text} />
      case 'thinking':
        return <Thinking text={b.text} />
      case 'tool':
        return <Tool b={b} />
      case 'large':
        return <Large row={b.row} />
      case 'unreadable':
        return <Unreadable />
      case 'row':
        return <One row={b.row} onMessage={onMessage} />
      case 'came':
        return <AsCame row={b.row} />
    }
  })()
  // "The harness's own frame" on a row: none for a block of deltas alone (decision 99).
  const raw = b.kind === 'text' || b.kind === 'thinking' || b.kind === 'tool' ? b.raw : b.kind === 'row' || b.kind === 'came' ? b.row.seq : null
  return (
    <div className="group px-4 py-1.5" data-block={b.kind} data-kind={b.kind === 'row' || b.kind === 'large' || b.kind === 'came' ? b.row.kind : undefined} data-file={b.file} data-generation={b.generation} data-seq={b.from}>
      <FoldRow.Provider value={row}>
        {body}
        {/* Keyed by its row: a block whose last row changed offers that row's frame afresh. */}
        {raw !== null && b.generation !== undefined && <Raw key={raw} agent={agent} file={b.file} generation={b.generation} seq={raw} />}
      </FoldRow.Provider>
    </div>
  )
}

/** The words of a harness's code under `prefix`: the dictionary's, else the code itself. */
function useCode() {
  const { t } = useAgentsText()
  return (prefix: string, code: unknown) => (hasText('agents', `${prefix}.${str(code)}`) ? t(`${prefix}.${str(code)}` as never) : shownText(code))
}

/** One row of a kind drawn on its own line. */
function One({ row, onMessage }: { row: OwnRow; onMessage: (message: string) => Promise<void> }) {
  const { t } = useAgentsText()
  const code = useCode()
  const b = row.fields
  const quiet = (text: string, tone?: string) => <p className={cn('text-xs', tone ?? 'text-ink-2')}>{text}</p>
  switch (row.kind) {
    case 'prompt':
      return <Prompt id={b.id} text={str(b.text)} onMessage={onMessage} />
    case 'request':
      return quiet(t('out.request', { kind: shownText(b.kind), summary: shownText(b.summary) }), TONE.you)
    case 'settled':
      return quiet(code('out.settled', b.how))
    case 'turn':
      return <Turn row={row} />
    case 'unusable':
      return quiet(code('out.unusable', b.reason), TONE.hold)
    case 'usable':
      return quiet(t('out.usable'))
    case 'notice':
      // Plain text, folded as any other; amber where its level says so (a warning, an error).
      return (
        <div className={b.level === 'warning' || b.level === 'error' ? TONE.amber : 'text-ink-2'}>
          <Plain text={str(b.text)} />
        </div>
      )
    case 'compacted':
      return quiet(t('out.compacted'))
    case 'stopped':
      return quiet(b.reason ? t('out.stoppedWhy', { why: shownText(b.reason) }) : t('out.stopped'))
    case 'closed':
      return quiet(t('out.closed'))
    case 'launch':
      return quiet(t('out.launch', { harness: shownText(b.harness), version: shownText(b.version), model: shownText(b.model) }))
    case 'state':
      return typeof b.runs_model === 'string' && b.session === undefined
        ? quiet(t('out.model', { model: shownText(b.runs_model) }))
        : quiet(t('out.state', { state: shownText(b.state) }))
    case 'other':
      return (
        <Folded label={t('out.other')}>
          <Plain text={JSON.stringify(b.native ?? row.body, null, 2)} />
        </Folded>
      )
    default:
      // A kind the page has no drawing of (wire.md 3).
      return <AsCame row={row as Read} />
  }
}

/** What the agent was given, and the message it came from. */
function Prompt({ id, text, onMessage }: { id: unknown; text: string; onMessage: RowsProps['onMessage'] }) {
  const { t } = useAgentsText()
  const opening = useOpening(onMessage)
  const m = promptMessage(id)
  return (
    <div className="flex flex-col gap-0.5">
      <p className="flex gap-1.5 text-xs text-ink-2">
        <span>{t('out.prompt')}</span>
        {m && (
          <button type="button" className="underline decoration-dotted underline-offset-2" onClick={() => opening.open(m)} data-message-link={m}>
            {t('out.message')}
          </button>
        )}
      </p>
      {opening.refused !== null && <RefusalLine error={opening.refused} />}
      <Plain text={text} lines={3} />
    </div>
  )
}

/** A row as it came (wire.md 3): its kind's name, its body as the JSON it is, whatever value. */
function AsCame({ row }: { row: OutputRow }) {
  return (
    <Folded label={shownText(row.kind)}>
      <Plain text={JSON.stringify(row.body, null, 2) ?? String(row.body)} />
    </Folded>
  )
}

/** A turn's divider: started, or ended with how, its usage and its diff when given. */
function Turn({ row }: { row: Read }) {
  const { t, num: n } = useAgentsText()
  const code = useCode()
  const b = row.fields
  const turn = row.turn ?? ''
  if (b.phase === 'started')
    return (
      <p className="flex items-center gap-2 text-xs text-ink-2" data-turn="started">
        <span className="h-px flex-1 bg-line" />
        {t('out.turnStarted', { turn })}
        <span className="h-px flex-1 bg-line" />
      </p>
    )
  const how = b.why === 'failed' ? t('out.how.failed') : code('out.how', b.how)
  const usage = b.usage as { input_tokens?: number; output_tokens?: number } | undefined
  return (
    <div className="flex flex-col gap-1" data-turn="ended">
      <p className="flex items-center gap-2 text-xs text-ink-2">
        <span className="h-px flex-1 bg-line" />
        {t('out.turnEnded', { turn, how })}
        {usage && typeof usage.input_tokens === 'number' && typeof usage.output_tokens === 'number' && <span>· {t('out.usage', { input: n(usage.input_tokens), output: n(usage.output_tokens) })}</span>}
        <span className="h-px flex-1 bg-line" />
      </p>
      {typeof b.diff === 'string' && b.diff && (
        <Folded label={t('out.turnDiff')}>
          <Diff text={b.diff} />
        </Folded>
      )}
    </div>
  )
}

/** A reasoning: "thinking", folded. */
function Thinking({ text }: { text: string }) {
  const { t } = useAgentsText()
  return (
    <Folded label={t('out.thinking')}>
      <Plain text={text} />
    </Folded>
  )
}

/** What a harness gave a tool: a text as it is, anything else as its JSON text. */
const shown = (v: unknown): string | null => (v === undefined || v === null || v === '' ? null : typeof v === 'string' ? v : JSON.stringify(v, null, 2))

/** An object's fields; none of anything else. */
const fields = (v: unknown): Record<string, unknown> => (typeof v === 'object' && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : {})

/**
 * The picture a block stands for, when the sidecar left its bytes to the row's frame: a block of
 * exactly the two shapes it writes (sidecar.md 4.1). Any other block is the harness's own.
 */
function pictureOf(block: unknown): { type: string; bytes: number } | null {
  const b = fields(block)
  const held = Object.keys(b).length === 2
  const p = held ? fields(b.source) : b
  const media = held ? p.media_type : p.mimeType
  if (b.type !== 'image' || Object.keys(p).length !== 4 || (held && p.type !== 'base64')) return null
  if (typeof media !== 'string' || !media.startsWith('image/') || !/^[0-9a-f]{64}$/.test(str(p.sha256))) return null
  return Number.isSafeInteger(p.bytes) && (p.bytes as number) >= 0 ? { type: media.slice('image/'.length).toUpperCase(), bytes: p.bytes as number } : null
}

/** A tool's output with a sentence in the place of each picture left to the frame: among its blocks, or those of its `content`. */
function useOutput() {
  const { t } = useAgentsText()
  const bytes = useBytes()
  const said = (block: unknown) => {
    const p = pictureOf(block)
    return p === null ? block : t('out.picture', { type: p.type, size: bytes(p.bytes) })
  }
  return (v: unknown): unknown => {
    if (Array.isArray(v)) return v.map(said)
    const { content } = fields(v)
    return Array.isArray(content) ? { ...fields(v), content: content.map(said) } : v
  }
}

/** A tool's start and result, each with its own record and frame. */
function Tool({ b: { row, start, text: streamed, state, diff } }: { b: Extract<Block, { kind: 'tool' }> }) {
  const { t } = useAgentsText()
  const code = useCode()
  const pictured = useOutput()
  const b = row?.fields ?? {}
  const result = state === 'completed' || state === 'output'
  const exit = num(b.exit)
  // A page starting at a result can still give its input.
  const input = result ? (start ? null : shown(b.input)) : shown(b.input) ?? streamed
  const output = result && (shown(pictured(b.output)) ?? streamed)
  const kind = str(b.tool ?? start?.fields.tool)
  return (
    <div className="flex flex-col gap-1 rounded-sm border border-line px-2.5 py-1.5" data-tool={kind}>
      <p className="flex flex-wrap items-baseline gap-x-2 text-xs">
        <span className="text-ink-2">{code('out.tool', kind)}</span>
        <span className="min-w-0 font-mono break-all">{shownText(b.title) || shownText(start?.fields.title)}</span>
        {state === 'completed' ? (
          <span className={cn(exit !== null && exit !== 0 ? TONE.hold : 'text-ink-2')} data-exit={exit ?? undefined}>
            {exit !== null ? t('out.exit', { code: exit }) : t('out.completed')}
          </span>
        ) : state === 'running' && row ? (
          <Running since={Date.parse(row.at)} />
        ) : state === 'started' || state === 'noEnd' ? (
          <span className="text-ink-2">{t(`out.${state}`)}</span>
        ) : null}
      </p>
      {input && (
        <div data-input="">
          <Plain text={input} part="input" />
        </div>
      )}
      {output && (
        <div data-output="">
          <Plain text={output} lines={OUTPUT_LINES} part="output" />
        </div>
      )}
      {diff && <Diff text={diff} />}
    </div>
  )
}

/** A running command's time, counted on the page in minutes (the manager's decision: the page's one clock). */
function Running({ since }: { since: number }) {
  const { t } = useAgentsText()
  const time = useSince()
  useMinute(true)
  return <span className={TONE.amber}>{t('out.running', { time: time(since) })}</span>
}

/** A row too large for a page: its kind and its sizes. */
function Large({ row }: { row: Extract<OutputItem, { large: unknown }> }) {
  const { t } = useAgentsText()
  const bytes = useBytes()
  return <p className="text-xs text-ink-2">{t('out.large', { kind: row.kind, body: bytes(row.large.body), raw: bytes(row.large.raw) })}</p>
}

function Unreadable() {
  const { t } = useAgentsText()
  return <p className="text-xs text-ink-2">{t('out.unreadable')}</p>
}

/** "The harness's own frame" of a row: read from the agent's machine when asked, shown as text. */
function Raw({ agent, file, generation, seq }: { agent: string; file: string; generation: number; seq: number }) {
  const { t } = useAgentsText()
  const words = useRefusalWords()
  const bytes = useBytes()
  const [got, setGot] = useState<{ item?: OutputItem; error?: unknown } | null>(null)
  const read = () => {
    setGot({})
    calls.outputRow(agent, seq, file, generation).then(
      item => setGot({ item }),
      error => setGot({ error }),
    )
  }
  if (got === null)
    return (
      <button type="button" className="text-[11px] text-ink-2 opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={read} data-raw-ask="">
        {t('out.raw')}
      </button>
    )
  const { item, error } = got
  return (
    <div className="mt-1 rounded-sm bg-sunken px-2 py-1" data-raw="">
      {error !== undefined ? (
        <p className="text-xs text-ink-2">{words(error)}</p>
      ) : item === undefined ? null : 'unreadable' in item ? (
        <Unreadable />
      ) : 'large' in item ? (
        <p className="text-xs text-ink-2">{t('out.large', { kind: item.kind, body: bytes(item.large.body), raw: bytes(item.large.raw) })}</p>
      ) : 'raw' in item && item.raw !== undefined ? (
        <Plain text={item.raw} part={`raw-${seq}`} />
      ) : (
        <p className="text-xs text-ink-2">{t('out.noRaw')}</p>
      )}
    </div>
  )
}
