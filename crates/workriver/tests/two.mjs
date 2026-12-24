// Judges what two.sh collected and writes the Chinese table. A run that proves nothing (a
// control that does not bite, a sample without its condition, a sample missing) is no result;
// a number over its limit is one, and stays. `node two.mjs check` tries each refusal.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const NEED = 50
const LIMITS = { send: [8, '发出到显示进行中', 100, 500], other: [10, '他人提交到显示', 500, 1500] }

/** Median, the 48th of 50 and the slowest. A smoke run has too few for the second. */
export function stats(xs, smoke) {
  assert(smoke || xs.length === NEED, `样本 ${xs.length} 个，要 ${NEED} 个`)
  assert(xs.length && xs.every(x => Number.isFinite(x) && x >= 0), '样本缺失或为负')
  const s = [...xs].sort((a, b) => a - b), r = x => Math.round(x * 100) / 100
  return { 中位数: r(s[Math.ceil(s.length / 2) - 1]), p95: smoke ? '样本少不列' : r(s[47]), 最慢: r(s.at(-1)) }
}

export function day(control, backlog) {
  for (const k of ['read', 'count', 'smoke', 'platform', 'release', 'arch', 'cpus', 'memory']) assert.equal(control[k], backlog[k], '两组配置不同：' + k)
  assert(!control.backlog && backlog.backlog && !control.commands && backlog.commands === backlog.count * backlog.each, '两组条件不对')
  const lines = []
  for (const g of [control, backlog]) {
    for (const k of ['send', 'other']) assert(g.control[k] >= g.held, `对照不灵：人为等 ${g.held} ms，${k} 只量到 ${g.control[k]} ms`)
    assert.deepEqual([g.spent.rows.from, g.spent.from.commands], [0, 0], '补完之后仍有积压')
  }
  const waits = s => s.rows.to > 0 && s.to.commands > 0
  assert(!waits(backlog.spent), '积压判据不灵')
  const counted = backlog.samples.slice(3), during = counted.filter(waits)
  const s = backlog.smoke
  assert(during.length, '没有一个样本取在两队都有积压时')
  const [first, last] = [during[0], during.at(-1)]
  const moved = [first.rows.from - last.rows.to, first.from.commands - last.to.commands]
  assert(moved[0] > 0 && moved[1] > 0, '取样期间两队没有都前进')
  const missing = !s && during.length < NEED
  lines.push(`甲 1 名 agent 收发，乙 ${backlog.count} 名 agent，每人 ${backlog.rows} 行、${backlog.each} 条命令，共 ${backlog.commands} 条命令。${backlog.read === 'service' ? '量到服务可读' : '量到 ' + backlog.read + ' 画出'}。`,
    `乙从连上到两队补完 ${(backlog.drained / 1000).toFixed(1)} 秒，逐行数、最后一行和每条命令结果都已核对。预热后两队积压都在的样本 ${during.length} 个${missing ? `，不足 ${NEED} 个，按缺样报，不给 p95` : ''}。`,
    `取样期间补发 ${moved[0]} 行，写回 ${moved[1]} 条命令。首个样本时还差 ${first.rows.from} 行、${first.from.commands} 条，末个样本后还差 ${last.rows.to} 行、${last.to.commands} 条。`, '',
    '|项|条件|样本|中位数 ms|第 48 个 ms|最慢 ms|目标 / 上限 ms|结果|', '|---|---|---:|---:|---:|---:|---|---|')
  let over = false
  for (const [k, [item, name, aim, limit]] of Object.entries(LIMITS)) {
    for (const [label, xs] of [['无积压', control.samples.slice(3)], ['乙在补发', during]]) {
      const few = s || label !== '无积压' && missing
      if (!xs.length) { lines.push(`|第 ${item} 项 ${name}|${label}|0|||||缺样|`); continue }
      const v = stats(xs.map(x => x[k]), few)
      const word = few ? (s ? '小样，不判' : '缺样，不判') : v.p95 <= aim ? '达到目标' : v.p95 <= limit ? '在上限内' : '超过上限'
      over ||= word === '超过上限'
      lines.push(`|第 ${item} 项 ${name}|${label}|${xs.length}|${v.中位数}|${few ? '不列' : v.p95}|${v.最慢}|${aim} / ${limit}|${word}|`)
    }
  }
  // Not the condition asked for, but what the user meets once the rows are there: kept in sight.
  const only = counted.filter(x => x.rows.from === 0 && x.to.commands > 0)
  if (only.length) for (const [k, [item, name, aim, limit]] of Object.entries(LIMITS)) {
    const v = stats(only.map(x => x[k]), true), past = only.filter(x => x[k] > limit).length
    lines.push(`|第 ${item} 项 ${name}|输出已补完，只剩命令（参考）|${only.length}|${v.中位数}|不列|${v.最慢}|${aim} / ${limit}|${past ? `${past} 个超过上限` : '都在上限内'}|`)
  }
  lines.push('', `对照：各人为等 ${control.held} ms，无积压组量到 ${control.control.send}、${control.control.other} ms，补发组 ${backlog.control.send}、${backlog.control.other} ms。同一台电脑，往返按 0 计，不代表跨机。`)
  return { lines, over, missing }
}

export function joining(text, smoke) {
  const rows = text.trim().split('\n').filter(l => l.startsWith('{')).map(l => JSON.parse(l))
  const counts = [...new Set(rows.map(r => r.agents))]
  assert.deepEqual(rows.map(r => r.item + r.agents), counts.flatMap(n => ['joining' + n, 'restart' + n]), '缺一组')
  if (!smoke) assert.deepEqual(counts, [20, 1000, 12000])
  const lines = ['|历史 agent|段|中位数 ms|第 48 个 ms|最慢 ms|人为加时后 ms|', '|---:|---|---:|---:|---:|---:|']
  const names = { sent: '开始连入 → 首条消息发出', confirmed: '→ 收到确认', connected: '→ 接通', first_work: '→ 首份工作开始执行', look: '重启时逐目录查旧锁', whole: '重启时打开服务全程', read: '其中读最高启动号', compose: '其中组成首条消息' }
  const line = (n, columns, samples, control = []) => columns.forEach((c, i) => {
    const v = stats(samples.map(s => s[i]), smoke)
    lines.push(`|${n}|${names[c]}|${v.中位数}|${v.p95}|${v.最慢}|${control[i] === undefined ? '' : Math.round(control[i])}|`)
  })
  for (const r of rows) {
    if (r.item === 'joining') assert(r.control[0] >= r.control_hold_ms, '对照不灵：发出前的等待没有量到')
    else assert(r.control[0] >= 5000, '对照不灵：占着的锁没有量到')
    line(r.agents, r.columns, r.samples, r.control)
    if (r.alone) line(r.agents, r.alone_columns, r.alone)
  }
  lines.push('', '首条消息字节数：' + rows.filter(r => r.bytes).map(r => `${r.agents} 个历史 agent ${r.bytes}`).join('，') + '。',
    '各段都从开始连入算起。每轮重启一次机器服务，再断一次、连一次。')
  return lines
}

export function size(s) {
  if (!s.smoke) for (const [k, n] of Object.entries({ project: 6, machine: 4, intent: 1500, line: 3500, task: 30000, finding: 45000, message: 500000, agent: 12000 })) {
    assert(s.count[k] >= n, `${k} 只有 ${s.count[k]}，要 ${n}`)
  }
  assert.equal(s.running.connected, 2, '不是两台在跑')
  for (const f of [s.main, s.output]) {
    const used = f.items.reduce((n, i) => n + i.bytes, 0)
    assert.equal(used + f.free * f.page, f.bytes, `页数对不上：全库 ${f.bytes}，各表 ${used}，空页 ${f.free}`)
  }
  const added = s.control.items.find(i => i.name === 'control')
  assert(added?.rows === 1000 && added.bytes >= 1_000_000 && added.bytes < 1_500_000, '对照不灵：加进去的一千行没有量到')
  for (const i of s.main.items.filter(i => i.name !== 'sqlite_schema')) assert.deepEqual(s.control.items.find(c => c.name === i.name), i, '对照动了别的表 ' + i.name)
  const mib = n => (n / 1048576).toFixed(2)
  const lines = [`数据集 ${s.profile}，生成 ${Math.round(s.seed.seconds)} 秒。` + Object.entries(s.count).map(([k, n]) => `${k} ${n}`).join('，') + `。输出 ${s.seed.output_rows} 行、${s.seed.output_files} 个文件。只有两台机器服务在跑。`]
  for (const [name, f, i] of [['主库', s.main, 0], ['输出库', s.output, 1]]) {
    lines.push('', `${name} ${mib(f.bytes)} MiB，空页 ${f.free}。日志另计：运行中 ${mib(s.running.wal[i])} MiB，停机后 ${mib(s.stopped.wal[i])} MiB。`, '',
      '|表或索引|属于|行数|字节|占比|', '|---|---|---:|---:|---:|')
    for (const x of f.items) lines.push(`|${x.name}|${x.type === 'index' ? x.of : ''}|${x.rows}|${x.bytes}|${(100 * x.bytes / f.bytes).toFixed(1)}%|`)
  }
  return lines
}

const [dir] = process.argv.slice(2)
if (import.meta.main && dir !== 'check') {
  const read = n => readFileSync(join(dir, n), 'utf8'), json = n => JSON.parse(read(n))
  const smoke = existsSync(join(dir, 'smoke'))
  const lines = []
  let over = false
  const part = (title, name, f) => {
    if (!existsSync(join(dir, name))) return
    lines.push('', '## ' + title, '')
    try { lines.push(...f()) } catch (e) {
      over = true
      lines.push('整组无效：' + String(e.message).split('\n')[0])
    }
  }
  part('一年数据的大小', 'size.json', () => size(json('size.json')))
  part('连入的两种成本', 'joining.jsonl', () => joining(read('joining.jsonl'), smoke))
  part('乙补发一天，甲照常用', 'backlog.json', () => {
    const r = day(json('control.json'), json('backlog.json'))
    over ||= r.over || r.missing
    return r.lines
  })
  if (existsSync(join(dir, 'where'))) lines.unshift(read('where').trim())
  writeFileSync(join(dir, 'summary.zh-CN.md'), lines.join('\n').trim() + '\n')
  console.log(lines.join('\n'))
  if (over) process.exitCode = 1
}

if (dir === 'check') {
  const left = (rows, commands) => ({ rows: { from: rows + 1, to: rows }, from: { commands: commands + 1 }, to: { commands } })
  const g = backlog => ({ read: 'service', smoke: false, backlog, count: 1, each: backlog ? 100 : 0, rows: backlog ? 1000 : 0, commands: backlog ? 100 : 0, held: 700, drained: 9000,
    control: { send: 800, other: 750 }, spent: { send: 1, other: 1, rows: { from: 0, to: 0 }, from: { commands: 0 }, to: { commands: 0 } },
    samples: Array.from({ length: 53 }, (_, i) => ({ send: 10 + i, other: 5, ...(backlog ? left(900 - i, 90 - i) : left(0, 0)) })) })
  const but = (f, backlog = true) => { const x = [g(false), g(true)]; f(x[Number(backlog)]); return () => day(...x) }
  test('a good pair of groups', () => {
    const r = day(g(false), g(true))
    assert(!r.over && !r.missing && r.lines.some(l => l.includes('|乙在补发|50|37|60|62|')))
  })
  test('a real overrun is kept', () => assert(but(x => x.samples.forEach(s => { s.send = 501 }))().over))
  test('the hold is not seen', () => assert.throws(but(x => { x.control.other = 699 }), /对照不灵/))
  test('another set-up', () => assert.throws(but(x => { x.count = 2 }, false), /配置不同/))
  test('the commands alone are listed too', () => assert(but(x => x.samples.slice(40).forEach(s => { s.rows = { from: 0, to: 0 }; s.send = 600 }))().lines.some(l => /只剩命令.*13 个超过上限/.test(l))))
  test('too few with the backlog there', () => assert(but(x => x.samples.slice(20).forEach(s => { s.to.commands = 0 }))().missing))
  test('none with the backlog there', () => assert.throws(but(x => x.samples.forEach(s => { s.to.commands = 0 })), /没有一个样本/))
  test('neither queue moved', () => assert.throws(but(x => x.samples.forEach(s => Object.assign(s, left(5, 5), { rows: { from: 5, to: 5 } }))), /没有都前进/))
  test('a sample missing without a backlog', () => assert.throws(but(x => { x.samples.pop() }, false), /样本 49 个/))
  const j = n => [{ item: 'joining', agents: n, bytes: 1, columns: ['sent'], samples: Array(50).fill([1]), control: [201], control_hold_ms: 200, alone_columns: ['read'], alone: Array(50).fill([1]) },
    { item: 'restart', agents: n, columns: ['look'], samples: Array(50).fill([1]), control: [5001] }]
  const text = rows => rows.map(r => JSON.stringify(r)).join('\n'), all = () => [20, 1000, 12000].flatMap(j)
  test('every size of the past', () => assert(joining(text(all())).some(l => l.startsWith('|12000|重启'))))
  test('one size missing', () => assert.throws(() => joining(text(all().slice(0, 5))), /缺一组/))
  test('a lock not waited for', () => assert.throws(() => joining(text(all().map(r => r.item === 'restart' ? { ...r, control: [4] } : r))), /对照不灵/))
  const items = [{ name: 'message', type: 'table', of: 'message', bytes: 8192, rows: 3 }]
  const file = { bytes: 8192, page: 4096, free: 0, items }
  const s = { smoke: true, profile: 'x', count: {}, seed: { seconds: 1 }, running: { connected: 2, wal: [0, 0] }, stopped: { wal: [0, 0] }, main: file, output: file,
    control: { items: [...items, { name: 'control', rows: 1000, bytes: 1_100_000 }] } }
  test('a size', () => assert(size(s).some(l => l.startsWith('|message|'))))
  test('a year that is not one', () => assert.throws(() => size({ ...s, smoke: false, count: { project: 1 } }), /project/))
  test('pages that are nobody\'s', () => assert.throws(() => size({ ...s, main: { ...file, bytes: 900_000 } }), /页数对不上/))
  test('the known rows not seen', () => assert.throws(() => size({ ...s, control: { items } }), /对照不灵/))
}
