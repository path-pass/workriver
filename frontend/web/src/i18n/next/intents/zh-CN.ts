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
  },
}
export default zh
