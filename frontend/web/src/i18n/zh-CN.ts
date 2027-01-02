// Chinese UI text. Typed against en.ts so a missing or extra key is a compile error.
// Chinese has one plural form, so the `_one` keys are left out.
import type { en, OneForm } from './en'

export const zhCN: OneForm<typeof en> = {
  rail: {
    noteMore: '展开',
    noteLess: '收起',
  },
  choice: {
    pick: '选项',
    answer: '回答',
    addNote: '补充一句',
    withNote: '要写原因',
    chose: '选了：{{label}}',
    noteNeeded: '原因（选这一项要写）',
    needNote: '选这一项要写明原因。',
    other: '都不是',
    otherHint: '写明要怎么做',
    otherNote: '要怎么做（选这一项要写）',
    otherNeedNote: '选这一项要写明要怎么做。',
    problemHint: '写明哪里不对',
    problemNote: '哪里不对，或为什么没法决定（选这一项要写）',
    problemNeedNote: '选这一项要写明哪里不对，或为什么没法决定。',
  },
  attach: {
    mdImage: '图片：{{name}}',
    mdDiagram: '图表',
    mdDiagramUnsupported: '此处不支持这种 Mermaid 图表。',
    mdDiagramChars: '这张图有 {{actual}} 个字符，超过了 {{limit}} 个字符的上限。',
    mdDiagramWord: '这张图中最长的连续非空白文本有 {{actual}} 个字符，超过了 {{limit}} 个字符的上限。',
    mdDiagramWeight: '这张图的绘制权重为 {{actual}}，超过了 {{limit}} 的上限。',
    mdDiagramFailed: '这张图画不出来，下面是它的原文。',
  },
  steps: {
    copy: '复制命令',
    copied: '已复制',
  },
  who: {
    writing: '{{name}}，正在写',
  },
}
