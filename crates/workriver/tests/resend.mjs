import assert from 'node:assert/strict'
import { test } from 'node:test'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { trace } from '../../../frontend/web/perf/approvalCheck.ts'

export function check(sample, events) {
  const { count, rows, heads, target, commands, notices } = sample
  assert.equal(Object.keys(heads).length, rows ? count : 0)
  const { start, all, unique, choices, origins } = trace(sample, events)
  const times = { ...start, walked: +unique('walked')[0] }
  assert.deepEqual(commands.map(c => c.seq), commands.map((_, i) => i + 1))
  assert.equal(all('stored-answer').length, commands.length, 'local commits')
  const refused = commands.filter(c => c.refused)
  assert.equal(notices.length, refused.length)
  assert.equal(new Set(notices).size, refused.length)
  const messages = new Set(all('message').map(e => e[2]))
  for (const id of notices) assert(messages.has(id), 'missing notice ' + id)
  assert.deepEqual(all('data-settling').map(e => +e[2]), refused.map(c => c.seq), 'refusal')
  const copies = all('copy')
  const waiting = new Set(Object.keys(heads))
  const noticeSeq = new Map(notices.map((id, i) => [id, refused[i].seq]))
  let decided = 0, answered = 0, stored = 0, saved = 0
  for (const [at, k, id, value, wait, hold] of events) {
    if (k === 'copy') {
      assert(+wait >= 0 && +hold > 0, 'page timing')
      if (+value >= heads[id] && waiting.delete(id)) {
        if (id === target) times.target = +at
        times.output = +at
      }
    }
    if (k === 'data-end') assert.equal(++answered, decided, 'answer before commit')
    if (k === 'stored-answer') {
      assert.equal(++stored, answered, 'local commit before answer')
      times.saved = +at
    }
    if (k === 'saved') {
      assert(++saved === stored, 'saved before commit')
      assert(times.saved >= times.decided && times.saved <= +at, 'missing local commit')
    }
    if (noticeSeq.has(id) && k === 'message') times.notice = +at
    if (k === 'data-committed' || (k === 'message' && noticeSeq.has(id))) {
      assert.equal(k === 'message' ? noticeSeq.get(id) : +id, ++decided, 'decision order')
      times.decided = +at
    }
  }
  if (rows) assert(times.target)
  times.end = Math.max(times.connected, times.saved ?? 0, times.output ?? 0, times.notice ?? 0)
  const { fromOpeningSentMs, fromConnectedMs } = origins(times)
  const max = i => copies.reduce((m, e) => Math.max(m, +e[i]), 0)
  return { end: times.end, openingSentMs: fromOpeningSentMs, connectedMs: fromConnectedMs,
    choices: choices(), lines: events.length,
    pages: copies.length, maxWaitNs: max(4), maxHoldNs: max(5) }
}

function compare(hour, day) {
  for (const [s, rows, each] of [[hour, 9000, 60], [day, 216000, 1440]]) {
    assert.deepEqual([s.count, s.mode, s.rows, s.each, s.peaks.length],
      [hour.count, hour.mode, hour.mode === 'commands' ? 0 : rows, hour.mode === 'output' ? 0 : each, 3])
  }
  const median = (s, i) => s.peaks.map(pair => pair[i]).sort((a,b) => a-b)[1]
  return [0, 1].map(i => median(day, i) - median(hour, i))
}

if (import.meta.main && process.argv[2] === 'check') {
  const hour = { count: 1, mode: 'mixed', rows: 9000, each: 60, peaks: [[9, 2], [8, 7], [15, 4]] }
  const day = { ...hour, rows: 216000, each: 1440, peaks: [[20, 11], [10, 10], [18, 9]] }
  test('day minus hour median peaks in KiB', () => assert.deepEqual(compare(hour, day), [9, 6]))
  test('different agent counts', () => assert.throws(() => compare(hour, { ...day, count: 20 })))
  test('smoke is not an hour', () => assert.throws(() => compare({ ...hour, rows: 6000 }, day)))

  const sample = { count: 2, rows: 1, heads: { a: 1, b: 1 }, target: 'a', commands: [{ seq: 1, recorded: 'x' }, { seq: 2, refused: 'doing' }], notices: ['y'] }
  sample.expected = structuredClone(sample.commands)
  const events = ['opening', 'opening-sent', 'bound', 'confirmed', 'connected', 'walked', 'chose-command', 'command 1', 'data-posted 1', 'data-committed 1', 'data-end 1 200', 'stored-answer', 'saved 1', 'chose-command', 'command 2', 'data-settling 2', 'message y', 'data-end 2 200', 'stored-answer', 'saved 2', 'chose-page', 'copy a 1 4 10', 'chose-page', 'copy b 1 2 7'].map((s, i) => [String(i), ...s.split(' ')])
  test('last of both histories', () => assert.equal(check(sample, events).end, 23))
  test('count both runs of turns', () => assert.deepEqual(check(sample, events).choices, {
    command: { count: 2, longest: 2 }, page: { count: 2, longest: 2 }, compare: { count: 0, longest: 0 },
  }))
  for (const k of ['chose-command', 'command', 'stored-answer', 'data-settling']) {
    test('missing ' + k, () => assert.throws(() => check(sample, events.filter(e => e[1] !== k))))
  }
  test('missing last agent', () => assert.throws(() => check(sample, events.slice(0, -1)), /history b/))
  test('before commit used as after', () => assert.throws(() => check(sample, events.map(e => e[1] === 'data-committed' ? [e[0], 'data-posted', '1'] : e)), /commit/))
  test('wrong number', () => assert.throws(() => check(sample, events.map(e => e[1] === 'saved' ? [e[0], 'saved', '2'] : e)), /saved/))
  test('missing notice', () => assert.throws(() => check(sample, events.filter(e => e[1] !== 'message')), /notice/))
  test('refusal counted as success', () => assert.throws(() => check({ ...sample, commands: [sample.commands[0], { seq: 2, recorded: 'x' }] }, events), /outcome/))
}

export function checkSettings(settings, platform) {
  const flush = Number(platform === 'darwin')
  for (const db of ['main', 'output', 'machine']) {
    assert.deepEqual(settings[db], { journal_mode: 'wal', synchronous: 2, fullfsync: flush, checkpoint_fullfsync: flush })
  }
}

function report(dir) {
  const file = name => readFileSync(join(dir, name), 'utf8').trim()
  const rounds = readdirSync(dir).filter(n => n.startsWith('round-')).map(name => {
    const s = JSON.parse(file(name + '/raw.json'))
    const events = file(name + '/events').split('\n').map(line => line.split(' '))
    const requests = JSON.parse(file(name + '/requests.json'))
    assert.equal(requests.length, s.commands.length)
    requests.forEach(({ seq, path }, i) => {
      assert.equal(seq, i + 1)
      assert.equal(path.endsWith('/start'), Boolean(s.commands[i].refused))
    })
    assert.equal(s.commands.length, s.each * s.count)
    assert.equal(s.histories.length, s.rows ? s.count : 0)
    checkSettings(s.settings, s.platform)
    if (s.mode === 'attachment') assert.equal(s.after.attachments - s.before.attachments, 31 * 1024 * 1024)
    const times = check(s, events)
    writeFileSync(join(dir, name, 'checked.json'), JSON.stringify(times))
    return { name, s, times }
  }).sort((a, b) => a.s.restart - b.s.restart)
  assert.equal(rounds.length, 3)
  const { s } = rounds[0]
  const group = ({ platform, release, arch, cpus, memory, mode, count, rows, each, settings }) =>
    ({ platform, release, arch, cpus, memory, mode, count, rows, each, settings })
  const table = [JSON.stringify(group(s)), '三轮共 ' + file('wall-seconds') + ' 秒。拒绝通知按消息与投递落库计，未测阅读。标记取墙钟整毫秒，每条都要打开、追加并关闭文件。内存单位为 KiB，服务顺序为数据、机器。Linux 用内核高水位 VmHWM，Mac 每 250 ms 和结束时抽样，可能漏峰。库文件和 WAL 增量按停机后计算，另列运行中快照，当时部分写入可能还在 WAL 内。差值不代表累计写入量。每页等待和持有纳秒数见 events 的 copy，逐表和索引字节见 raw.json。', '',
    '|项目|' + rounds.map(r => r.name).join('|') + '|中位数|', '|---|---:|---:|---:|---:|']
  const metrics = rounds.map(({ s: run, times }) => {
    assert.deepEqual(group(run), group(s))
    const m = { 种子: run.seedMs, 准备与留存: run.prepareMs, 输出生成: run.generateMs, 重启至绑定: run.startupMs,
      事件行数: times.lines, 页数: times.pages, 最长等待ns: times.maxWaitNs, 最长持有ns: times.maxHoldNs }
    for (const [kind, label] of [['command', '命令'], ['page', '输出页'], ['compare', 'Compare 批次']]) {
      m['选择' + label] = times.choices[kind].count
      m['最长连续' + label] = times.choices[kind].longest
    }
    for (const [label, clock] of [['发出开场', times.openingSentMs], ['接通', times.connectedMs]]) {
      for (const [key, t] of Object.entries(clock)) m[label + ' → ' + key] = t
      if (clock.saved > 0) m[label + ' 命令/秒'] = run.commands.length * 1000 / clock.saved
      if (clock.output > 0) m[label + ' 输出行/秒'] = s.rows * s.count * 1000 / clock.output
    }
    for (const [i, service] of ['数据', '机器'].entries()) {
      m[service + '起始'] = run.initial[i].rss
      m[service + '峰值'] = run.peak[i]
    }
    for (const [when, disk] of [['运行中', run.running], ['停机后', run.after]]) {
      disk.files.forEach(({ name, bytes, wal }, i) => {
        m[when + ' ' + name + ' 增量 B'] = bytes - run.before.files[i].bytes
        m[when + ' ' + name + ' WAL 增量 B'] = wal - run.before.files[i].wal
      })
    }
    m['附件 B'] = run.after.attachments
    return m
  })
  for (const k of Object.keys(metrics[0])) {
    const values = metrics.map(m => Number(m[k].toFixed(2)))
    table.push('|' + k + '|' + values.join('|') + '|' + values.sort((a,b) => a-b)[1] + '|')
  }
  table.push('', '结论：通过')
  writeFileSync(join(dir, 'summary.zh-CN.md'), table.join('\n') + '\n')
  return { ...group(s), peaks: rounds.map(r => r.s.peak) }
}

const [first, second] = process.argv.slice(2)
if (import.meta.main && first !== 'check') {
  const hour = report(first)
  if (second) {
    const day = report(second)
    const { rows, each, peaks, ...device } = hour
    for (const k in device) assert.deepEqual(day[k], device[k], k)
    const delta = compare(hour, day)
    const line = '同人数同模式，数据、机器服务峰值 KiB。小时 ' + JSON.stringify(peaks) +
      '，全天 ' + JSON.stringify(day.peaks) + '，各自中位数之差（全天减小时）' + JSON.stringify(delta)
    console.log(line)
    writeFileSync(join(second, 'comparison.zh-CN.md'), line + '\n')
  }
}
