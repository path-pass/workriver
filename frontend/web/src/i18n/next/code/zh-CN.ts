import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  noCode: '这个 intent 没有产出代码的线。',
  line: '线',
  lineState: { closed: '已关闭', dropped: '已放弃' },
  commit: '提交',
  wholeLine: '整条线',
  moreCommits: '更早的提交没有列出。',
  readAt: '读于 {{time}}',
  readAgain: '重新读取',
  files_other: '{{count}} 个文件',
  noFiles: '没有改动。',
  diff: '改动',
  tree: {
    label: '改动的文件',
    filter: '筛选文件',
    noMatch: '没有匹配的文件。',
    show: '显示文件',
    hide: '隐藏文件',
    menu: '{{path}} 的操作',
    addPath: '把路径加入消息',
    copyPath: '复制路径',
  },
  status: { A: '新增', M: '修改', D: '删除', T: '类型改变' },
  note: {
    binary: '二进制文件：不显示。',
    omitted: '太大或不是文本：没有读取。',
    noLines: '没有可显示的行。',
  },
  mode: '权限 {{from}} → {{to}}',
  reading: '正在读后面的文件…',
  addToMessage: '加入消息',
  copy: '复制',
  pickLine: '选中第 {{n}} 行',
  pickRemoved: '选中已删除的第 {{n}} 行',
  removed: '已删除',
  picked: '选中的行',
}
export default zhCN
