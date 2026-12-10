import type { OneForm } from '@/i18n/en'
import type en from './en'

const ja: OneForm<typeof en> = {
  unreachable: 'サービスが応答しません',
  signedOut: 'セッションが終了しました。もう一度サインインしてください',
  sessionMoved: 'このブラウザはその間にサインインし直しました。何も送っていません。もう一度試してください',
  unknown: '問題が発生しました',
  codes: {
    work_intent_not_draft: 'この intent はもう下書きではありません。',
    work_intent_not_delegated: 'この intent は委任されていません。',
    work_intent_not_open: 'この intent は終了しています。',
    work_machine_not_active: 'そのマシンはアクティブではありません。',
    work_project_not_open: 'このプロジェクトはアーカイブ済みです。',
    work_team_not_finished: 'チームはまだ完了していません。',
    work_team_ended: 'チームは終了しています。',
    work_teamlead_not_ended: 'teamlead はまだ動いています。',
    work_no_team_yet: 'この intent にはまだチームがありません。',
    projects_not_open: 'このプロジェクトはアーカイブ済みです。',
    projects_archived: 'このプロジェクトはアーカイブ済みです。',
    projects_manager_not_ended: 'manager はまだ動いています。',
    projects_repository_name: 'リポジトリ名には英数字、ドット、ハイフン、アンダースコアのみ使えます。',
    projects_repository_name_taken: 'このプロジェクトには同じ名前のリポジトリがあります。',
    projects_repository_has_open_line: 'まだ intent がこのリポジトリで作業しています。',
    projects_repository_removed: 'このリポジトリは削除されました。',
    projects_bad_source: 'リポジトリにこのソースは使えません。',
    projects_machine_removed: 'そのマシンは削除されました。',
    projects_machine_not_registered: 'そのマシンは登録されていません。',
    diff_no_code: 'このラインはコードを生みません。',
    diff_not_in_line: 'そのコミットはこのラインのものではありません。',
    diff_no_base: 'このラインのブランチはベースと交わりません。',
    diff_unreadable: 'このラインのコードはここでは読めません：リポジトリ、ブランチ、またはベースがありません。',
    diff_elsewhere: 'このラインのコードは別のマシンにあり、ここからは読みません。',
    position_invalid: 'その間に一覧が変わりました。最初から読み直してください。',
    http_bad_body: 'リクエストを理解できませんでした。',
  },
}
export default ja
