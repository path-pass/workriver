// A conversation (src/next/chat/): its list of messages, their state lines.
const en = {
  list: 'Messages',
  empty: 'No messages yet.',
  you: 'You',
  workriver: 'workriver',
  chip: { notHere: 'not here', earlier: 'earlier attempt' },
  role: { manager: 'manager', teamlead: 'teamlead', worker: 'worker', blind: 'blind worker' },
  showAll: 'show all',
  reply: 'reply in thread',
  replies_one: '{{count}} reply',
  replies_other: '{{count}} replies',
  // Section 9's words, by the delivery's word.
  word: {
    not_delivered: 'not delivered',
    not_delivered_ended: 'not delivered',
    in_progress: 'in progress',
    took_effect: 'took effect',
    did_not_take_effect: 'did not take effect',
    cannot_be_confirmed: 'cannot be confirmed',
    taken_back: 'taken back',
  },
  // An ended delivery's reason, by its code; the words say what it was.
  reason: {
    turn_ended: 'not delivered: that turn has ended',
    request_ended: 'not delivered: the request has ended',
    not_visible: "not delivered: it sees only its review's thread",
    cannot_read: "not delivered: the agent's machine cannot read this request",
    refused: 'did not take effect: the harness refused it',
    no_output: 'did not take effect: the turn ended with no output',
    other: '{{word}}: {{reason}}',
  },
  // The agent's state beside the words, when it is not running (as its line has it).
  agent: {
    closed: 'the agent is closed',
    stopped: 'stopped',
    starting: 'starting',
    lost: 'its sidecar does not answer',
    idle: 'idle',
    working: 'working',
    blocked: 'waiting for you',
    never: 'start number 0',
  },
  unusable: {
    quota: 'its harness cannot be used: quota, since {{since}}',
    sign_in: 'its harness cannot be used: its sign-in expired, since {{since}}',
    other: 'its harness cannot be used: {{reason}}, since {{since}}',
  },
  // A waiting message's place among its agent's waiting messages, by the language's ordinal.
  place: { one: '{{n}}st in line', two: '{{n}}nd in line', few: '{{n}}rd in line', other: '{{n}}th in line' },
  begun: 'begun {{time}}',
  waiting: 'written {{time}}',
  output: 'its output since',
}
export default en
