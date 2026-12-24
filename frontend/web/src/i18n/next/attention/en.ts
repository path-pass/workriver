// "Needs you" (src/next/attention/, page.md 7.2): its groups, its rows, the notification.
const en = {
  nothing: 'Nothing needs you.',
  // Rows that came while the list is open: a click puts them in.
  fresh_one: '{{count}} new',
  fresh_other: '{{count}} new',
  // Each group's head counts its rows in words.
  groups: {
    gates_one: '{{count}} gate',
    gates_other: '{{count}} gates',
    approvals_one: '{{count}} request',
    approvals_other: '{{count}} requests',
    messages_one: '{{count}} message to you',
    messages_other: '{{count}} messages to you',
    cutOff_one: '{{count}} machine cut off',
    cutOff_other: '{{count}} machines cut off',
    signIn_one: '{{count}} expired sign-in',
    signIn_other: '{{count}} expired sign-ins',
  },
  since: 'since {{when}}',
  open: 'Open it where it is',
  // A row answered here, kept in its place until the list is opened again.
  answeredHere: 'answered here',
  readHere: 'marked read here',
  // A row whose thing was settled elsewhere while the list is open.
  settled: 'no longer waits',
  markRead: 'mark read',
  markReadNote: 'Marks this message and every earlier one to you in its conversation as read.',
  projectChannel: '{{project}}, its channel',
  signIn: "{{harness}}'s sign-in expired on {{machine}}",
  agents_one: '{{count}} agent',
  agents_other: '{{count}} agents',
  cutOff: 'cut off since {{when}}',
  waitingAgents_one: '{{count}} agent, including pending starts',
  waitingAgents_other: '{{count}} agents, including pending starts',
  noControl: 'Sign in again on that machine.',
  // A desktop notification of a new row.
  notify: {
    gate: 'A gate waits for you',
    approval: '{{agent}} asks you',
    message: 'A message to you',
    cutOff: 'A machine is cut off',
    signIn: 'A sign-in expired',
  },
}
export default en
