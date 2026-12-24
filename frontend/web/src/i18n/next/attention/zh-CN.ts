import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  nothing: '没有需要你处理的事。',
  fresh_other: '新到 {{count}} 条',
  groups: {
    gates_other: '关卡 {{count}} 条',
    approvals_other: '请求 {{count}} 条',
    messages_other: '给你的消息 {{count}} 条',
    cutOff_other: '机器断线 {{count}} 台',
    signIn_other: '登录过期 {{count}} 处',
  },
  since: '{{when}} 起',
  open: '在它所在的位置打开',
  // A row answered here, kept in its place until the list is opened again.
  answeredHere: '已在此回答',
  settled: '已不再等待',
  readHere: '已在此标为已读',
  markRead: '标为已读',
  markReadNote: '把这条消息，以及它所在对话里更早给你的消息，都标为已读。',
  projectChannel: '{{project}} 的频道',
  signIn: '{{machine}} 上 {{harness}} 的登录已过期',
  agents_other: '{{count}} 个 agent',
  cutOff: '从 {{when}} 起断线',
  waitingAgents_other: '{{count}} 个 agent，含等待启动的',
  noControl: '请在那台机器上重新登录。',
  notify: {
    gate: '有关卡在等你',
    approval: '{{agent}} 在问你',
    message: '有给你的消息',
    cutOff: '有机器断线了',
    signIn: '有登录过期了',
  },
}
export default zhCN
