import type { OneForm } from '@/i18n/en'
import type en from './en'

const zh: OneForm<typeof en> = {
  goal: '目标',
  note: '委派说明',
  more: '更多',
  less: '收起',
  key: {
    label: '线',
    fold: '收起',
    folded_other: '{{count}} 条线',
    only: '只看 {{line}}',
    more_other: '+ {{count}} 条',
    filter: '按分支筛选',
    close: '关闭',
    none: '还没有线。',
    state: { open: '进行中', closed: '已关闭', dropped: '已放弃' },
    merged: '已合并 {{sha}}',
    failed: '合并失败',
    withdrawn: '已撤回',
    requested: '已请求合并',
    spike: '实验 · 不合并',
    learned: '学到的：{{text}}',
  },
  graph: {
    label: '流程',
    empty: '还没有任务。',
    blind: '盲审',
    laying: '正在排布图…',
    failed: '图没能排布出来。',
    timedOut: '{{s}} 秒内没能排布出图。',
    retry: '重试',
    aria: {
      node: '任务',
      edge: '依赖',
      edgeLabel: '{{after}} 在 {{before}} 之后',
      nodeHelp: '按 Enter 或空格选中这个任务，并在右侧显示它。图是只读的：不能在这里移动、连接或删除任务。',
      edgeHelp: '一条依赖：下面的任务在上面的任务之后。',
      moved: '这张图上的任务不能移动。',
      minimap: '图的概览',
      handle: '依赖与任务相接的位置',
    },
  },
}
export default zh
