// The page of one thing to answer or to read (src/next/answer/, page.md 5.4).
const en = {
  // What it is, before its title; a gate has its kind's word.
  kind: { question: 'Question', approval: 'Approval', rules: 'Rules', message: 'Message' },
  input: 'Input',
  output: 'Output',
  talk: 'Talk',
  // Every word between the user and the agents in its thread.
  all: 'All {{n}}',
  // The title of an approval that is a form.
  form_one: '{{agent}} asks {{count}} question',
  form_other: '{{agent}} asks {{count}} questions',
  // Beside a gate's output: the tasks that come after it.
  waiting_one: '{{count}} task waits for this',
  waiting_other: '{{count}} tasks wait for this',
  // Where the page leads once nothing is left to do on it, before the title of that.
  next: 'Next to answer',
  nextRead: 'Next to read',
}
export default en
