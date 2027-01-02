import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  kind: { question: '質問', approval: '承認', rules: 'ルール', message: 'メッセージ' },
  input: '入力',
  output: '出力',
  talk: '会話',
  all: 'すべて（{{n}} 件）',
  form_other: '{{agent}} から {{count}} 件の質問',
  waiting_other: '{{count}} 件のタスクが待っています',
  next: '次の回答待ち',
  nextRead: '次の未読',
}
export default ja
