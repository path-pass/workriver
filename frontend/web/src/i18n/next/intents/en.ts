// An intent's flow (src/next/intents/): its goal and note, the line key, the graph.
const en = {
  goal: 'Goal',
  note: 'Delegation note',
  more: 'more',
  less: 'less',
  key: {
    label: 'Lines',
    fold: 'fold',
    folded_one: '{{count}} line',
    folded_other: '{{count}} lines',
    only: 'only {{line}}',
    more_one: '+ {{count}} more',
    more_other: '+ {{count}} more',
    filter: 'Filter by branch',
    close: 'close',
    none: 'No lines yet.',
    state: { open: 'open', closed: 'closed', dropped: 'dropped' },
    merged: 'merged {{sha}}',
    failed: 'failed',
    withdrawn: 'withdrawn',
    requested: 'requested',
    spike: 'spike · not merged',
    learned: 'Learned: {{text}}',
  },
  graph: {
    label: 'Flow',
    empty: 'No tasks yet.',
    blind: 'blind',
  },
}
export default en
