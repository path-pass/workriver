import { Folded } from '@/content/Prose'
import { MarkdownView } from '../../app/MarkdownView'
import { CHAT_MARKDOWN } from '../../chat/refs'

/** A text of the record, its ids as chips; a long one folded, with "show more". */
export function Prose({ text, fold = true }: { text: string; fold?: boolean }) {
  const body = <MarkdownView text={text} compact extend={CHAT_MARKDOWN} webLinks />
  return fold ? <Folded text={text}>{body}</Folded> : body
}
