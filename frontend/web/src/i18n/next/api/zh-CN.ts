import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  unreachable: '服务没有响应',
  signedOut: '会话已结束，请重新登录',
  sessionMoved: '这个浏览器刚刚重新登录了；这次什么也没发送，请再试一次',
  unknown: '出了点问题',
  codes: {
    work_intent_not_draft: '这个 intent 已经不是草稿。',
    work_intent_not_delegated: '这个 intent 没有委派。',
    work_intent_not_open: '这个 intent 已经结束。',
    work_machine_not_active: '那台机器不是活动的。',
    work_project_not_open: '这个项目已归档。',
    work_team_not_finished: '团队还没完成。',
    work_team_ended: '团队已经结束。',
    work_teamlead_not_ended: 'teamlead 还在运行。',
    work_no_team_yet: '这个 intent 还没有团队。',
    projects_not_open: '这个项目已归档。',
    projects_archived: '这个项目已归档。',
    projects_manager_not_ended: 'manager 还在运行。',
    projects_repository_name: '仓库名只能包含字母、数字、点、短横线和下划线。',
    projects_repository_name_taken: '这个项目已有同名仓库。',
    projects_repository_has_open_line: '还有 intent 在这个仓库里工作。',
    projects_repository_removed: '这个仓库已移除。',
    projects_bad_source: '仓库不能用这个来源。',
    projects_machine_removed: '那台机器已移除。',
    projects_machine_not_registered: '那台机器没有登记。',
    diff_no_code: '这条线不产出代码。',
    diff_not_in_line: '那个提交不属于这条线。',
    diff_no_base: '这条线的分支和它的基线没有交汇点。',
    diff_unreadable: '这里读不了这条线的代码：它的仓库、分支或基线不在这里。',
    diff_elsewhere: '这条线的代码在另一台机器上，不从这里读。',
    position_invalid: '列表在这期间变了；请从头再读一次。',
    http_bad_body: '请求无法理解。',
  },
}
export default zhCN
