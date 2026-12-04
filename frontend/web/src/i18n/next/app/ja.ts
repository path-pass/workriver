import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  close: '閉じる',
  copyDetails: '詳細をコピー',
  couldNotRead: '読み込めませんでした：{{words}}',
  tryAgain: '再試行',
  notHere: 'ここにはありません。存在しないか、閲覧できません。',
  later: 'ページのこの部分は後の段階で作られます。',
  pickProject: '左でプロジェクトを選んでください。',
  narrow: { bar: '場所', projects: 'プロジェクト', work: '作業', conversation: '会話' },
  left: { open: 'プロジェクトを開く', label: 'プロジェクトと intent', resize: '左列の幅を変更' },
  middle: { label: '作業' },
  right: { label: '会話とあなたを待つもの', resize: '右列の幅を変更', conversation: '会話', needs: 'あなた待ち' },
  views: { flow: 'フロー', code: 'コード', agents: 'Agents', merges: 'マージ', todos: 'ToDo', manager: 'Manager' },
  first: {
    title: '最初のプロジェクトを追加',
    lead: 'プロジェクトはリポジトリ、manager、intent をまとめます。ここかコマンドラインで追加します。',
    add: 'プロジェクトを追加',
    command: 'またはターミナルで：',
  },
  project: 'プロジェクト',
  on: '{{machine}} 上',
  noMachine: 'マシンなし',
  earlier: 'これは以前の試みで、放棄されました。',
  present: '現在の {{name}} へ',
  delegateToStart: 'この intent は下書きです。マシンに委任すると始まります。',
  delegate: '委任…',
  machines: 'マシン',
  projectChannel: 'プロジェクトのチャンネル',
  intentChannel: 'intent のチャンネル',
  goTo: '移動',
  goToPlaceholder: 'プロジェクトか intent（名前かタイトル）',
  nothingFound: 'その名前はありません。',
  lost: '未接続：表示内容は古い可能性があります。再試行中…',
  lostSince: '{{time}} から未接続：表示内容は古い可能性があります。再試行中…',
}
export default ja
