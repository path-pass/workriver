import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  nothing: '対応が必要なものはありません。',
  fresh_other: '新着 {{count}} 件',
  groups: {
    gates_other: 'ゲート {{count}} 件',
    approvals_other: 'リクエスト {{count}} 件',
    messages_other: 'あなた宛てのメッセージ {{count}} 件',
    cutOff_other: '切断中のマシン {{count}} 台',
    signIn_other: 'サインイン期限切れ {{count}} 件',
  },
  since: '{{when}} から',
  open: 'その場所で開く',
  // A row answered here, kept in its place until the list is opened again.
  answeredHere: 'ここで回答済み',
  settled: 'もう待っていません',
  readHere: 'ここで既読にしました',
  markRead: '既読にする',
  markReadNote: 'このメッセージと、同じ会話でそれより前のあなた宛てのメッセージをすべて既読にします。',
  projectChannel: '{{project}} のチャンネル',
  signIn: '{{machine}} の {{harness}} のサインインが期限切れです',
  agents_other: 'エージェント {{count}} 件',
  cutOff: '{{when}} から切断中',
  waitingAgents_other: 'agent {{count}} 件（起動待ちを含む）',
  noControl: 'そのマシンでサインインし直してください。',
  notify: {
    gate: 'ゲートがあなたを待っています',
    approval: '{{agent}} があなたに尋ねています',
    message: 'あなた宛てのメッセージ',
    cutOff: 'マシンが切断されています',
    signIn: 'サインインが期限切れです',
  },
}
export default ja
