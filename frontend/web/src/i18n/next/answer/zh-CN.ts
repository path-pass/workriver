import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  kind: { question: '提问', approval: '批准', rules: '规矩', message: '消息' },
  input: '输入',
  output: '输出',
  talk: '对话',
  form_other: '{{agent}} 问了 {{count}} 个问题',
  waiting_other: '{{count}} 个任务在等它',
}
export default zhCN
