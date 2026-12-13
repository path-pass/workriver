// A card (page.md 8): a system message drawn by its record, in its place in the conversation.
// The record's kind is the event the service posted (`work/posts.rs`, `merges/posts.rs`,
// `agents/mod.rs`, `delivery/posts.rs`), one arm each in Records.tsx, and a kind it does not
// know is a fault (never an empty card); a system message with no record stays the
// quiet line Message.tsx draws. Every card has "copy id" (the record's id).
import { createContext } from 'react'
import { CopyButton } from '@/ui/CopyButton'
import type { Message, Record as CardRecord } from '../../api/wire'
import { useChatText } from '../text'
import { Shown } from './Records'

/** What a card of this conversation knows of its place: the intent's page name (`i14`), for a task's name. */
export const CardPlace = createContext<{ intentNo?: string }>({})

/** A system message (its kind; its author may be an agent whose act it records) that carries a record. */
export type Carded = Message & { record: CardRecord }

export function Card({ m }: { m: Carded }) {
  return (
    <div className="flex flex-col gap-1" data-card={m.record.kind}>
      <Shown m={m} kind={m.record.kind} />
      <CopyId id={m.record.id} />
    </div>
  )
}

function CopyId({ id }: { id: string }) {
  const { t } = useChatText()
  return (
    <span className="self-start" data-copy-id={id}>
      <CopyButton text={id} label={t('card.copyId')} />
    </span>
  )
}
