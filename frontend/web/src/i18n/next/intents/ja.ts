import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  goal: '目標',
  note: '委任メモ',
  more: 'もっと見る',
  less: '閉じる',
  key: {
    label: 'ライン',
    fold: '折りたたむ',
    folded_other: 'ライン {{count}} 本',
    only: '{{line}} のみ',
    more_other: '+ ほか {{count}} 本',
    filter: 'ブランチで絞り込む',
    close: '閉じる',
    none: 'ラインはまだありません。',
    state: { open: '進行中', closed: '完了', dropped: '中止' },
    merged: 'マージ済み {{sha}}',
    failed: 'マージ失敗',
    withdrawn: '取り下げ',
    requested: 'マージ依頼中',
    spike: '実験 · マージしない',
    learned: 'わかったこと：{{text}}',
  },
  graph: {
    label: 'フロー',
    empty: 'タスクはまだありません。',
    blind: 'ブラインド',
    laying: 'グラフをレイアウトしています…',
    failed: 'グラフをレイアウトできませんでした。',
    timedOut: '{{s}} 秒以内にグラフをレイアウトできませんでした。',
    retry: '再試行',
    aria: {
      node: 'タスク',
      edge: '依存関係',
      edgeLabel: '{{after}} は {{before}} の後',
      nodeHelp: 'Enter または Space でタスクを選び、右側に表示します。グラフは読み取り専用で、ここではタスクを移動・接続・削除できません。',
      edgeHelp: '依存関係：下のタスクは上のタスクの後に行います。',
      moved: 'このグラフではタスクは移動しません。',
      minimap: 'グラフの概要',
      handle: '依存関係がタスクに接する位置',
    },
  },
}
export default ja
