import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  nothing: '対応が必要なものはありません。',
  fresh_other: '新着 {{count}} 件',
  groups: {
    blocking: 'ブロック中',
    seats: 'manager と teamlead',
    machines: 'マシン',
    decisions: '判断待ち',
    messages: 'メッセージ',
  },
  stopped: '{{task}}：{{agent}} が {{ago}}前に納品せずに止まりました',
  stoppedGone: '{{task}}：{{agent}} はもういません',
  leadGone: '{{intent}}：teamlead が動いていません',
  leadKeepsStopping: '{{intent}}：teamlead が {{tries}} 回続けて停止し、自動では起動しません',
  managerKeepsStopping: '{{project}}：manager が {{tries}} 回続けて停止し、自動では起動しません',
  suggested_other: 'エージェントの提案あり {{count, number}} 件',
  // A message marked read here, kept in its place until the list is opened again.
  settled: 'もう待っていません',
  readHere: 'ここで既読にしました',
  markRead: '既読にする',
  markReadNote: 'このメッセージと、同じ会話でそれより前のあなた宛てのメッセージをすべて既読にします。',
  projectChannel: '{{project}} のチャンネル',
  signIn: '{{machine}} の {{harness}} のサインインが期限切れです',
  agents_other: 'エージェント {{count}} 件',
  cutOff: '{{machine}}：{{when}} から切断中',
  waitingAgents_other: 'agent {{count}} 件（起動待ちを含む）',
  noControl: 'そのマシンでサインインし直してください。',
  quota: '{{machine}} の {{harness}} の利用枠を使い切りました',
  quotaAgents_other: 'エージェント {{count}} 件が待っています',
  goesOn: '利用枠が戻ると、自動で続けます。',
  notify: {
    gate: '手動ステップがあなたを待っています',
    approval: '{{agent}} があなたに尋ねています',
    stopped: '{{agent}} が納品せずに止まりました',
    lead: 'teamlead が動いていません',
    manager: 'manager が動いていません',
    findings: '指摘があなたの判断を待っています',
    message: 'あなた宛てのメッセージ',
    cutOff: 'マシンが切断されています',
    signIn: 'サインインが期限切れです',
    quota: '利用枠を使い切りました',
  },
}
export default ja
