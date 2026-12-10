import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  list: '消息',
  empty: '还没有消息。',
  you: '你',
  workriver: 'workriver',
  chip: { notHere: '不在这里', earlier: '以前的尝试' },
  role: { manager: 'manager', teamlead: 'teamlead', worker: 'worker', blind: '盲审 worker' },
  showAll: '显示全部',
  reply: '在线程里回复',
  replies_other: '{{count}} 条回复',
  word: {
    not_delivered: '未送达',
    not_delivered_ended: '未送达',
    in_progress: '进行中',
    took_effect: '已生效',
    did_not_take_effect: '未生效',
    cannot_be_confirmed: '无法确认',
    taken_back: '已撤回',
  },
  reason: {
    turn_ended: '未送达：那一轮已经结束',
    request_ended: '未送达：请求已经结束',
    not_visible: '未送达：它只看得到自己评审的线程',
    cannot_read: '未送达：agent 所在的机器读不了这个请求',
    refused: '未生效：harness 拒绝了它',
    no_output: '未生效：这一轮结束时没有输出',
    other: '{{word}}：{{reason}}',
  },
  agent: {
    closed: 'agent 已关闭',
    stopped: '已停止',
    starting: '正在启动',
    lost: '它的 sidecar 没有回应',
    idle: '空闲',
    working: '工作中',
    blocked: '在等你',
    never: '启动次数 0',
  },
  unusable: {
    quota: '它的 harness 现在用不了：额度用完，自 {{since}}',
    sign_in: '它的 harness 现在用不了：登录已过期，自 {{since}}',
    other: '它的 harness 现在用不了：{{reason}}，自 {{since}}',
  },
  place: { one: '排第 {{n}} 位', two: '排第 {{n}} 位', few: '排第 {{n}} 位', other: '排第 {{n}} 位' },
  begun: '开始于 {{time}}',
  waiting: '写于 {{time}}',
  output: '看它此后的输出',
}
export default zhCN
