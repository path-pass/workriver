// Japanese UI text. Typed against en.ts so a missing or extra key is a compile error.
// Japanese has one plural form, so the `_one` keys are left out.
import type { en, OneForm } from './en'

export const ja: OneForm<typeof en> = {
  rail: {
    noteMore: 'もっと見る',
    noteLess: '折りたたむ',
  },
  choice: {
    pick: '選択肢',
    answer: '回答する',
    addNote: 'メモを追加',
    withNote: '理由が必要',
    chose: '選択：{{label}}',
    noteNeeded: '理由（この回答には必須）',
    needNote: 'この回答には理由のメモが必要です。',
    other: 'どれでもない',
    otherHint: 'どうするかを書く',
    otherNote: '代わりにどうするか（この回答には必須）',
    otherNeedNote: 'この回答には、代わりにどうするかのメモが必要です。',
    problemHint: '何が問題かを書く',
    problemNote: '何が問題か、または決められない理由（この回答には必須）',
    problemNeedNote: 'この回答には、何が問題か、または決められない理由のメモが必要です。',
  },
  attach: {
    mdImage: '画像：{{name}}',
    mdDiagram: '図',
    mdDiagramUnsupported: 'この種類の Mermaid 図には対応していません。',
    mdDiagramChars: 'この図は {{actual}} 文字あり、上限の {{limit}} 文字を超えています。',
    mdDiagramWord: 'この図で空白を挟まない最長の文字列は {{actual}} 文字あり、上限の {{limit}} 文字を超えています。',
    mdDiagramWeight: 'この図の描画負荷は {{actual}} で、上限の {{limit}} を超えています。',
    mdDiagramFailed: 'この図は描けませんでした。元のテキストを下に表示しています。',
  },
  steps: {
    copy: 'コマンドをコピー',
    copied: 'コピーしました',
  },
  who: {
    writing: '{{name}}、作成中',
  },
}
