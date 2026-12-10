// A card (page.md 8): a system message drawn by its record, in its place in the conversation.
// The record's kind is the event the service posted (`work/posts.rs`, `merges/posts.rs`,
// `agents/mod.rs`, `delivery/posts.rs`), one arm each; a system message with no record stays the
// quiet line Message.tsx draws. Every card has "copy id" (the record's id).
import { createContext, type ReactNode } from 'react'
import { CopyButton } from '@/ui/CopyButton'
import type { Message, RecordKind, Record_ } from '../../api/types'
import { useChatText } from '../text'
import { Shown } from './Records'

/** What a card of this conversation knows of its place: the intent's page name (`i14`), for a task's name. */
export const CardPlace = createContext<{ intentNo?: string }>({})

/** A system message (its kind; its author may be an agent whose act it records) that carries a record. */
export type Carded = Message & { record: Record_ }

export function Card({ m }: { m: Carded }) {
  return (
    <div className="flex flex-col gap-1" data-card={m.record.kind}>
      {body(m)}
      <CopyId id={m.record.id} />
    </div>
  )
}

function body(m: Carded): ReactNode {
  const kind: RecordKind = m.record.kind
  switch (kind) {
    case 'task':
    case 'assigned':
    case 'delivered':
    case 'gate':
    case 'gate_answered':
    case 'finding':
    case 'line':
    case 'team':
    case 'intent':
    case 'todo':
    case 'merge_request':
    case 'merge_result':
    case 'agent':
    case 'approval':
    case 'delivery_failed':
      return <Shown m={m} kind={kind} />
  }
}

function CopyId({ id }: { id: string }) {
  const { t } = useChatText()
  return (
    <span className="self-start" data-copy-id={id}>
      <CopyButton text={id} label={t('card.copyId')} />
    </span>
  )
}
