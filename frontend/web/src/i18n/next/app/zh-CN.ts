import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  close: '关闭',
  copyDetails: '复制详情',
  couldNotRead: '读取失败：{{words}}',
  tryAgain: '重试',
  notHere: '这里没有：它不存在，或不归你看。',
  later: '页面的这一部分在后续步骤中完成。',
  pickProject: '在左侧选一个项目。',
  narrow: { bar: '位置', projects: '项目', work: '工作', conversation: '对话' },
  left: { open: '打开项目', label: '项目和 intent', resize: '调整左栏宽度' },
  middle: { label: '工作' },
  right: { label: '对话和需要你的事', resize: '调整右栏宽度', conversation: '对话', needs: '需要你' },
  views: { flow: '流程', code: '代码', agents: 'Agents', merges: '合并', todos: '待办', manager: 'Manager' },
  first: {
    title: '添加第一个项目',
    lead: '项目包含它的仓库、manager 和 intent。在这里添加，或在命令行添加。',
    add: '添加项目',
    command: '或者在终端里：',
  },
  project: '项目',
  on: '在 {{machine}}',
  noMachine: '还没有机器',
  earlier: '这是一次较早的尝试，已放弃。',
  present: '前往现在的 {{name}}',
  delegateToStart: '这个 intent 还是草稿：委派到一台机器上才会开始。',
  delegate: '委派…',
  machines: '机器',
  projectChannel: '项目频道',
  intentChannel: 'intent 频道',
  goTo: '前往',
  goToPlaceholder: '项目或 intent，按名称或标题',
  nothingFound: '没有这个名字。',
  lost: '未连接：显示的内容可能已过时。正在重试…',
  lostSince: '自 {{time}} 起未连接：显示的内容可能已过时。正在重试…',
}
export default zhCN
