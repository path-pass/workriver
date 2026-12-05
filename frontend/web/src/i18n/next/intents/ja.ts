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
  },
}
export default ja
