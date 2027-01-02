// Messages as the page holds them. The service answers a list with each record its cards show
// once, beside the messages, by id (`Records`); here each message's record is given what the
// card draws of it, one object shared by all that name it. Every read of messages goes through
// `shown` or `shownOne`, so nothing after this file knows of the table.
import { notRead, type Receipt } from './client'
import type * as wire from './wire'

/** A card's record: with what it draws of it, absent when the reader may not read that. */
export type CardRecord = wire.Record & { task?: wire.TaskCard; finding?: wire.FindingCard; todo?: wire.TodoCard; rules?: wire.RulesCard; schedule?: wire.ScheduleCard; approval?: wire.Approval }
export type Message = Omit<wire.Message, 'record'> & { record: CardRecord | null }
type Held<T extends { records: wire.Records }> = Omit<T, 'records' | 'messages' | 'items' | 'message'>
export type ChatPage = Held<wire.ChatPage> & { messages: Message[] }
export type MessagePage = Held<wire.MessagePage> & { items: Message[] }
export type MessageOne = Held<wire.MessageOne> & { message: Message }
export type Needs = Omit<wire.Needs, 'messages'> & { messages: MessagePage }

function recordOf(r: wire.Record, { tasks, findings, todos, rules, schedules, approvals }: wire.Records): CardRecord {
  switch (r.kind) {
    case 'task':
    case 'assigned':
    case 'delivered':
    case 'gate':
    case 'gate_answered':
    case 'task_noted':
    case 'task_dropped':
    case 'task_held':
      return { ...r, task: tasks[r.id] }
    case 'finding':
    case 'finding_noted':
    case 'finding_decided':
      return { ...r, finding: findings[r.id] }
    case 'todo':
      return { ...r, todo: todos[r.id] }
    case 'rules':
      return { ...r, rules: rules[r.id] }
    case 'schedule_suggestion':
      return { ...r, schedule: schedules[r.id] }
    case 'approval':
      return { ...r, approval: approvals[r.id] }
    default:
      return r
  }
}

/** Messages of a list, each with its record from the list's table. */
export const shown = (messages: wire.Message[], records: wire.Records): Message[] =>
  messages.map(m => ({ ...m, record: m.record && recordOf(m.record, records) }))

export const shownPage = ({ items, records, ...rest }: wire.MessagePage): MessagePage => ({ ...rest, items: shown(items, records) })

const one = ({ message, records, ...rest }: wire.MessageOne): MessageOne => ({ ...rest, message: shown([message], records)[0]! })
/** One message, or the receipt of a write that was not read back, which has none. */
export function shownOne(r: Receipt<wire.MessageOne>): Receipt<MessageOne>
export function shownOne(r: wire.MessageOne): MessageOne
export function shownOne(r: Receipt<wire.MessageOne>): Receipt<MessageOne> {
  return notRead(r) ? r : one(r)
}
