import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  noCode: 'この intent にはコードを生むラインがありません。',
  line: 'ライン',
  lineState: { closed: '終了', dropped: '破棄' },
  commit: 'コミット',
  wholeLine: 'ライン全体',
  moreCommits: 'それより古いコミットは一覧にありません。',
  readAt: '{{time}} に読み込み',
  readAgain: '読み直す',
  files_other: '{{count}} ファイル',
  noFiles: '変更はありません。',
  tree: {
    label: '変更されたファイル',
    filter: 'ファイルを絞り込む',
    noMatch: '一致するファイルはありません。',
    show: 'ファイルを表示',
    hide: 'ファイルを隠す',
    menu: '{{path}} の操作',
  },
  status: { A: '追加', M: '変更', D: '削除', T: '種類の変更' },
  note: {
    binary: 'バイナリファイル：表示しません。',
    omitted: '大きすぎるか、テキストではありません：読み込んでいません。',
    noText: '表示できるテキストはありません。',
    noLines: '変更された行はありません。',
    tooDifferent: '違いが大きすぎて行ごとに比較できません：すべての行を削除・追加として表示します。',
  },
  reading: '次のファイルを読み込み中…',
  addToMessage: 'メッセージに追加',
  copy: 'コピー',
  copied: 'コピーしました',
  removed: '削除',
  picked: '選択した行',
}
export default ja
