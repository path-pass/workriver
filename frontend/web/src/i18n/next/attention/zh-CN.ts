import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  nothing: '没有需要你处理的事。',
  fresh_other: '新到 {{count}} 条',
  groups: {
    blocking: '卡住了',
    seats: 'manager 和 teamlead',
    machines: '机器',
    decisions: '待决定',
    messages: '消息',
  },
  stopped: '{{task}}：{{agent}} {{ago}}前停下了，没有交付',
  stoppedGone: '{{task}}：{{agent}} 已不在了',
  leadGone: '{{intent}}：teamlead 没有在运行',
  leadKeepsStopping: '{{intent}}：teamlead 连续 {{tries}} 次停止，不再自动启动',
  managerKeepsStopping: '{{project}}：manager 连续 {{tries}} 次停止，不再自动启动',
  suggested_other: '{{count, number}} 条有 agent 建议',
  // A message marked read here, kept in its place until the list is opened again.
  settled: '已不再等待',
  readHere: '已在此标为已读',
  markRead: '标为已读',
  markReadNote: '把这条消息，以及它所在对话里更早给你的消息，都标为已读。',
  projectChannel: '{{project}} 的频道',
  signIn: '{{machine}} 上 {{harness}} 的登录已过期',
  agents_other: '{{count}} 个 agent',
  cutOff: '{{machine}}：从 {{when}} 起断线',
  waitingAgents_other: '{{count}} 个 agent，含等待启动的',
  noControl: '请在那台机器上重新登录。',
  quota: '{{machine}} 上 {{harness}} 的额度已用完',
  quotaAgents_other: '{{count}} 个 agent 在等',
  goesOn: '额度恢复后会自己接着做。',
  notify: {
    gate: '有事要你动手',
    approval: '{{agent}} 在问你',
    stopped: '{{agent}} 停下了，没有交付',
    lead: '有 teamlead 没在运行',
    manager: '有 manager 没在运行',
    findings: '有发现等你决定',
    message: '有给你的消息',
    cutOff: '有机器断线了',
    signIn: '有登录过期了',
    quota: '有额度用完了',
  },
}
export default zhCN
