import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  open: '{{name}} を開く',
  download: 'ダウンロード',
  downloadName: '{{name}} をダウンロード',
  prev: '前のファイル（←）',
  next: '次のファイル（→）',
  counter: '{{n}} / {{count}}',
  remove: '{{name}} を削除',
  close: '閉じる',
  loading: '読み込み中…',
  failed: '{{name}} を読めませんでした。もう一度試す',
  cut: '{{size}} のうち最初の {{shown}} です。残りはダウンロードしてください。',
}
export default ja
