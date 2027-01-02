// "Needs you" (src/next/attention/, page.md 7.2): its groups, its rows, the notification.
const en = {
  nothing: 'Nothing needs you.',
  // Rows that came while the list is open: a click puts them in.
  fresh_one: '{{count}} new',
  fresh_other: '{{count}} new',
  // The groups, and the words of the rows.
  groups: {
    blocking: 'Blocking',
    seats: 'Managers and teamleads',
    machines: 'Machines',
    decisions: 'Decisions',
    messages: 'Messages',
  },
  // What an agent asks and does not wait for, and a manager's suggestion: which text it changes.
  asks: '{{agent}} asks',
  // How many more questions it asks.
  more: '+{{count}}',
  rules: {
    everyone: 'Change the rules for everyone',
    leads: 'Change the rules for running the work',
    manager: 'Change the rules for the manager',
  },
  stopped: '{{task}}: {{agent}} stopped {{ago}} ago without delivering',
  stoppedGone: '{{task}}: {{agent}} is gone',
  leadGone: '{{intent}}: its teamlead is not running',
  // Started again and again, each time ending soon: it is not started again.
  leadKeepsStopping: '{{intent}}: its teamlead stopped {{tries}} times in a row and is not started again',
  managerKeepsStopping: '{{project}}: its manager stopped {{tries}} times in a row and is not started again',
  suggested_one: '{{count, number}} with an agent suggestion',
  suggested_other: '{{count, number}} with an agent suggestion',
  // A message marked read here, kept in its place until the list is opened again.
  readHere: 'marked read here',
  // A row whose thing was settled elsewhere while the list is open.
  settled: 'no longer waits',
  markRead: 'mark read',
  markReadNote: 'Marks this message and every earlier one to you in its conversation as read.',
  projectChannel: '{{project}}, its channel',
  signIn: "{{harness}}'s sign-in expired on {{machine}}",
  agents_one: '{{count}} agent',
  agents_other: '{{count}} agents',
  cutOff: '{{machine}}: cut off since {{when}}',
  waitingAgents_one: '{{count}} agent, including pending starts',
  waitingAgents_other: '{{count}} agents, including pending starts',
  noControl: 'Sign in again on that machine.',
  quota: "{{harness}}'s quota is used up on {{machine}}",
  // The agents a message waits for: their sidecars go on with it.
  quotaAgents_one: '{{count}} agent waiting',
  quotaAgents_other: '{{count}} agents waiting',
  goesOn: 'Goes on by itself once the quota is back.',
  failing: 'An internal part of workriver keeps failing. See the log.',
  // Followed by the command that shows it.
  failingLog: 'Log: the terminal of workriver serve; if installed on Linux:',
  // A desktop notification of a new row.
  notify: {
    gate: 'A manual step waits for you',
    approval: '{{agent}} asks you',
    stopped: '{{agent}} stopped without delivering',
    lead: 'A teamlead is not running',
    manager: 'A manager is not running',
    findings: 'Findings wait for your decision',
    message: 'A message to you',
    cutOff: 'A machine is cut off',
    signIn: 'A sign-in expired',
    quota: 'A quota is used up',
    failing: 'workriver keeps failing inside',
  },
}
export default en
