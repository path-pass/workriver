import assert from 'node:assert/strict'

export type Sample = {
  calibration?: boolean
  change?: number
  supply?: { start?: number; end: number; count: number }
  view: { card: string; first: number; ready: number; inView?: number; frameMs?: number }
  row: { id: string; card: string; generation: number; request: number }
  request: { approval: string; generation: number; seq: number }
  agent: string
  heads: Record<string, number>
  commands: { seq: number; recorded?: string; refused?: string }[]
  expected: { seq: number; recorded?: string; refused?: string }[]
}

function since(times: Record<string, number>, origin: number) {
  return Object.fromEntries(Object.entries(times).map(([k, t]) => [k, t - origin]))
}

export function trace({ heads, commands, expected }: Pick<Sample, 'heads' | 'commands' | 'expected'>, events: string[][]) {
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
  const start = Object.fromEntries(['opening', 'opening-sent', 'bound', 'confirmed', 'connected'].map(k => [k, Number(unique(k)[0])]))
  const through = new Map(all('copy').map(e => [e[2], Number(e[3])]))
  for (const [id, last] of Object.entries(heads)) {
    assert(through.get(id)! >= last, 'missing history ' + id)
  }
  assert.deepEqual(commands, expected, 'wrong command outcome')
  const sequence = expected.map(x => x.seq)
  assert.equal(all('chose-command').length, sequence.length, 'missing choice')
  for (const k of ['command', 'data-end', 'saved']) {
    assert.deepEqual(all(k).map(e => Number(e[2])), sequence, 'wrong order or missing ' + k)
  }
  assert(all('data-end').every(e => e[3] === '200'), 'command exchange failed')
  assert.deepEqual(all('data-committed').map(e => Number(e[2])),
    expected.filter(x => x.recorded !== undefined).map(x => x.seq), 'incorrect commit count')
  let done = 0
  for (const e of events) {
    if (e[1] === 'data-end') done = Number(e[2])
    if (e[1] === 'saved') assert.equal(done, Number(e[2]), 'early answer')
  }
  function choices(stop?: string[]) {
    const choices: Record<string, { count: number; longest: number }> = {
      command: { count: 0, longest: 0 }, page: { count: 0, longest: 0 }, compare: { count: 0, longest: 0 },
    }
    let last = '', streak = 0
    for (const event of events) {
      if (event === stop) break
      if (!event[1].startsWith('chose-')) continue
      const kind = event[1].slice(6)
      streak = last === kind ? streak + 1 : 1
      last = kind
      choices[kind].count++
      choices[kind].longest = Math.max(choices[kind].longest, streak)
    }
    return choices
  }
  const origins = (times: Record<string, number>) => ({
    fromOpeningSentMs: since(times, start['opening-sent']), fromConnectedMs: since(times, start.connected),
  })
  return { start, all, unique, choices, origins }
}

// The card's message, request row, copied sequence and HTTP answer must all
// identify one pending request. Count commits, including repeated piece heads.
export function check(run: Sample, events: string[][]) {
  const { view, row, request, heads, agent, commands } = run
  assert(row.id && row.card === view.card && row.id === request.approval &&
    row.request === request.seq && row.generation === request.generation, 'wrong request')
  const { start, all, unique, choices, origins } = trace(run, events)
  const posted = unique('message', row.card)
  const released = heads[agent] ? unique('released') : undefined
  const cardAt = events.indexOf(posted)
  if (released) assert(cardAt < events.indexOf(released) && (!run.calibration || view.first <= Number(released[0])), 'early release')
  const copies = events.slice(cardAt + 1).filter(e => e[1] === 'copy')
  assert(!events.slice(0, cardAt).some(e => e[1] === 'copy' && heads[e[2]]), 'early history')
  const index = copies.findIndex(e => e[2] === agent && Number(e[3]) >= request.seq)
  assert(index >= 0, 'missing request copy')
  const before = copies.slice(0, index)
  const changed = run.change && copies.find(e => e[2] === agent && Number(e[3]) >= run.change!)
  if (run.change) assert(changed && Number(changed[0]) <= view.ready, 'missing change')
  const copied = Number(copies[index][0])
  assert(view.ready >= copied && view.ready >= view.first, 'invalid browser time')
  const times = {
    ...start,
    card: Number(posted[0]), first: view.first, copied, ready: view.ready,
    ...(released ? { release: Number(released[0]) } : {}),
    ...(changed ? { change: Number(changed[0]) } : {}),
    ...(run.supply ? { supplyEnd: run.supply.end, supplyStart: run.supply.start ?? run.supply.end } : {}),
    ...(commands.length ? { decided: Number(all('data-end').at(-1)![0]), stored: Number(all('saved').at(-1)![0]) } : {}),
  }
  return {
    choices: choices(copies[index]), frameMs: view.frameMs, toCentreMs: view.inView === undefined ? undefined : view.first - view.inView,
    savedAtPaint: all('saved').filter(e => Number(e[0]) <= view.first).length,
    savedAtReady: all('saved').filter(e => Number(e[0]) <= view.ready).length,
    supply: run.supply && { ...run.supply, beforeEnd: view.ready <= run.supply.end },
    seconds: (view.ready - view.first) / 1000, ahead: before.filter(e => e[2] === agent).length,
    agents: new Set(before.map(e => e[2]).filter(id => heads[id])).size,
    allAgents: new Set(before.map(e => e[2])).size,
    fromReleaseMs: since(times, Number((released ?? posted)[0])),
    ...origins(times),
  }
}
