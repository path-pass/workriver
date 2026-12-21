import assert from "node:assert/strict"

export type Sample = {
  view: { card: string; first: number; ready: number }
  row: { id: string; card: string; generation: number; request: number }
  request: { approval: string; generation: number; seq: number }
  agent: string
  heads: Record<string, number>
  commands: { seq: number; recorded?: string; refused?: string }[]
  expected: { seq: number; recorded?: string; refused?: string }[]
}

// The card's message, request row, copied sequence and HTTP answer must all
// identify one pending request. Count commits, including repeated piece heads.
export function check(run: Sample, events: string[][]) {
  const { view, row, request, heads, agent, commands, expected } = run
  assert(row.id && row.card === view.card && row.id === request.approval &&
    row.request === request.seq && row.generation === request.generation, 'wrong request')
  const byKind = new Map<string, string[][]>()
  for (const e of events) {
    if (['left', 'failed', 'retry', 'unsaved'].includes(e[1])) throw Error(e.join(' '))
    if (!byKind.has(e[1])) byKind.set(e[1], [])
    byKind.get(e[1])!.push(e)
  }
  const all = (k: string) => byKind.get(k) ?? []
  function unique(k: string, id?: string) {
    const hits = all(k).filter(e => !id || id === e[2])
    assert.equal(hits.length, 1, 'missing or repeated ' + k)
    return hits[0]
  }
  const start = ['opening', 'opening-sent', 'bound', 'confirmed', 'connected'].map(k => unique(k))
  const posted = unique('message', row.card)
  const released = unique('released')
  const cardAt = events.indexOf(posted)
  assert(cardAt < events.indexOf(released) && view.first <= Number(released[0]), 'early release')
  const copies = all('copy')
  assert(!events.slice(0, cardAt).some(e => e[1] === 'copy' && heads[e[2]]), 'early history')
  const index = copies.findIndex(e => e[2] === agent && Number(e[3]) >= request.seq)
  assert(index >= 0, 'missing request copy')
  const before = copies.slice(0, index)
  const through = new Map(copies.map(e => [e[2], Number(e[3])]))
  for (const [id, last] of Object.entries(heads)) {
    assert(through.get(id)! >= last, 'missing history ' + id)
  }
  const copied = Number(copies[index][0])
  assert(view.ready >= copied && view.ready >= view.first, 'invalid browser time')
  assert.deepEqual(commands, expected, 'wrong command outcome')
  const sequence = expected.map(x => x.seq)
  assert.equal(all('chose-command').length, sequence.length, 'missing choice')
  for (const k of ['command', 'data-end', 'saved']) {
    assert.deepEqual(all(k).map(e => Number(e[2])), sequence, 'wrong order or missing ' + k)
  }
  assert(all('data-end').every(e => e[3] === '200'), 'command exchange failed')
  assert.deepEqual(all('data-committed').map(e => Number(e[2])),
    expected.filter(x => x.recorded !== undefined).map(x => x.seq), 'incorrect success count')
  const times = {
    ...Object.fromEntries(start.map(e => [e[1], Number(e[0])])),
    card: Number(posted[0]), first: view.first, release: Number(released[0]), copied, ready: view.ready,
    ...(commands.length ? { decided: Number(all('data-end').at(-1)![0]), stored: Number(all('saved').at(-1)![0]) } : {}),
  }
  const since = (origin: number) => Object.fromEntries(Object.entries(times).map(([k, t]) => [k, t - origin]))
  return {
    seconds: (view.ready - view.first) / 1000, ahead: before.filter(e => e[2] === agent).length,
    agents: new Set(before.map(e => e[2]).filter(id => heads[id])).size,
    allAgents: new Set(before.map(e => e[2])).size,
    fromOpeningSentMs: since(Number(start[1][0])), fromConnectedMs: since(Number(start[4][0])),
  }
}
