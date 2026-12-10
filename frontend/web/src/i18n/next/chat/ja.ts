import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  list: 'メッセージ',
  empty: 'まだメッセージはありません。',
  you: 'あなた',
  workriver: 'workriver',
  chip: { notHere: 'ここにはありません', earlier: '以前の試み' },
  role: { manager: 'manager', teamlead: 'teamlead', worker: 'worker', blind: 'ブラインド worker' },
  showAll: 'すべて表示',
  reply: 'スレッドで返信',
  replies_other: '返信 {{count}} 件',
  word: {
    not_delivered: '未配信',
    not_delivered_ended: '未配信',
    in_progress: '処理中',
    took_effect: '反映済み',
    did_not_take_effect: '反映されず',
    cannot_be_confirmed: '確認できない',
    taken_back: '取り消し済み',
  },
  reason: {
    turn_ended: '未配信：そのターンは終わっています',
    request_ended: '未配信：リクエストは終わっています',
    not_visible: '未配信：自分のレビューのスレッドしか見えません',
    cannot_read: '未配信：エージェントのマシンがこのリクエストを読めません',
    refused: '反映されず：ハーネスが拒否しました',
    no_output: '反映されず：出力のないままターンが終わりました',
    other: '{{word}}：{{reason}}',
  },
  agent: {
    closed: 'エージェントは閉じています',
    stopped: '停止',
    starting: '起動中',
    lost: 'サイドカーが応答しません',
    idle: '待機中',
    working: '作業中',
    blocked: 'あなたを待っています',
    never: '起動回数 0',
  },
  unusable: {
    quota: 'ハーネスが使えません：クォータ切れ、{{since}} から',
    sign_in: 'ハーネスが使えません：サインインの期限切れ、{{since}} から',
    other: 'ハーネスが使えません：{{reason}}、{{since}} から',
  },
  place: { one: '{{n}} 番目', two: '{{n}} 番目', few: '{{n}} 番目', other: '{{n}} 番目' },
  begun: '{{time}} に開始',
  waiting: '{{time}} に送信',
  output: 'それ以降の出力を見る',
}
export default ja
