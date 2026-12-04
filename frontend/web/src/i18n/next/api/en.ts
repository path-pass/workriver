// The service's answers in words (src/next/api/): a refusal by its code.
const en = {
  unreachable: 'the service does not answer',
  signedOut: 'the session ended; sign in again',
  unknown: 'something went wrong',
  codes: {
    work_intent_not_draft: 'This intent is no longer a draft.',
    work_intent_not_delegated: 'This intent is not delegated.',
    work_intent_not_open: 'This intent has ended.',
    work_machine_not_active: 'That machine is not active.',
    work_project_not_open: 'This project is archived.',
    work_team_not_finished: 'The team has not finished.',
    work_team_ended: 'The team has ended.',
    work_teamlead_not_ended: 'The teamlead is still running.',
    work_no_team_yet: 'This intent has no team yet.',
    projects_not_open: 'This project is archived.',
    projects_archived: 'This project is archived.',
    projects_manager_not_ended: 'The manager is still running.',
    projects_repository_name: 'A repository name is letters, digits, dots, dashes and underscores.',
    projects_repository_name_taken: 'This project already has a repository by that name.',
    projects_repository_has_open_line: 'An intent still works in this repository.',
    projects_repository_removed: 'This repository was removed.',
    projects_bad_source: 'That is not a source a repository can have.',
    projects_machine_removed: 'That machine was removed.',
    projects_machine_not_registered: 'That machine is not registered.',
    http_bad_body: 'The request was not understood.',
  },
}
export default en
