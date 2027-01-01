// Judges what two.sh collected and writes the Chinese table. A run that proves nothing (a
// control that does not bite, a sample without its condition, a sample missing) is no result;
// a number over its limit is one, and stays. `node two.mjs check` tries each refusal.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const NEED = 50
/** The rows one agent writes in a day, at one each 400 ms (perf.md 5). */
const DAY = 216_000
/** What each kind of run has to have; a smoke run's past is shorter. */
const PARTS = { page: () => ['day'], linux: smoke => ['size', ...(smoke ? [20, 100] : [20, 1000, 12000]).map(n => 'joining-' + n), 'day'] }
/** The tests of each kind (two.perf.ts), by name. */
const TESTS = {
  size: ['the size of a year'],
  ...Object.fromEntries([['page', 'on screen'], ['service', 'read']].map(([k, how]) => [k, [`the always-on machine with nothing kept, ${how}`, `the always-on machine while the second sends what it kept, ${how}`]])),
}
const LIMITS = { send: [8, '发出到显示进行中', 100, 500], other: [10, '他人提交到显示', 500, 1500] }

/** What Playwright's JSON says became of each test: exactly those of the kind, each passed at its
 *  first run. */
export function ran(kind, result) {
  const all = s => [...(s.specs ?? []), ...(s.suites ?? []).flatMap(all)]
  const specs = all(result)
  assert.deepEqual(specs.map(s => s.title), TESTS[kind], `跑的不是这些用例：${specs.map(s => s.title).join('；') || '一个也没有'}`)
  assert(!result.errors?.length, '用例之外有错误')
  for (const s of specs) assert(s.ok && s.tests.length === 1 && s.tests[0].status === 'expected' && s.tests[0].results.length === 1 && s.tests[0].results[0].status === 'passed', `没有通过：${s.title}`)
}
const example = kind => ({ errors: [], suites: [{ specs: TESTS[kind].map(title => ({ title, ok: true, tests: [{ status: 'expected', results: [{ status: 'passed' }] }] })) }] })

/** Median, the 48th of 50 and the slowest. A smoke run has too few for the second. */
export function stats(xs, smoke, least = 0) {
  assert(smoke || xs.length === NEED, `样本 ${xs.length} 个，要 ${NEED} 个`)
  assert(xs.length && xs.every(x => Number.isFinite(x) && x >= least), '样本缺失或为负')
  const s = [...xs].sort((a, b) => a - b), r = x => Math.round(x * 100) / 100
  return { 中位数: r(s[Math.ceil(s.length / 2) - 1]), p95: smoke ? '样本少不列' : r(s[47]), 最慢: r(s.at(-1)) }
}

/** A held stretch that this very operation met: it came to it, was kept there, and was seen only
 *  after. A long time alone proves nothing: it may be slow by itself. */
function met(name, c, held) {
  const came = name === 'send' ? c.arrived : Math.max(c.entered, c.committed)
  const order = name === 'send' ? [c.entered, c.sent, c.arrived, c.released, c.committed, c.seen] : [c.committed, came, c.released, c.seen]
  assert(order.every((t, i) => Number.isFinite(t) && (!i || t >= order[i - 1])), `对照不灵：${name} 没有碰到人为的等待：${order}`)
  assert(c.released - came >= held / 2 && c.ms >= c.released - came, `对照不灵：${name} 只被挡住 ${c.released - came} ms，量到 ${c.ms} ms`)
}

/** From the keypress to the drawing, by the times kept of one message. `arrived` is reckoned back
 *  from the commit's mark by the time the write says it took; `begun` is the time the update that
 *  puts it in progress writes down (delivery.begun_at), before that update is itself committed. */
const STEPS = [['sent', 'asked', '按下 → 请求发出'], ['asked', 'arrived', '→ 开始写入（按写耗时倒推）'], ['arrived', 'committed', '→ 消息提交后的标记'], ['committed', 'begun', '→ 进行中的时间戳（UPDATE 时，它自己提交之前）'], ['begun', 'answered', '→ 带进行中的回答到页'], ['answered', 'seen', '→ 画出']]
/** The times are of one computer, read by the browser and by the services, and kept to about a
 *  millisecond: ends that cross by more than this many ms are no order at all. */
const CLOCK = 5
/** Item 10 begins at the mark the service writes after its commit: a read can have the message first.
 *  Such a sample counts as it was read, below nothing. */
const LEAST = { send: 0, other: -CLOCK }

export function day(control, backlog) {
  for (const k of ['read', 'count', 'smoke', 'platform', 'release', 'arch', 'cpus', 'memory']) assert.equal(control[k], backlog[k], '两组配置不同：' + k)
  assert(!control.backlog && backlog.backlog && !control.commands && backlog.commands === backlog.count * backlog.each, '两组条件不对')
  const lines = []
  for (const g of [control, backlog]) {
    for (const k of ['send', 'other']) met(k, g.control.of[k], g.held)
    for (const { send, other, of } of [g.control, ...g.samples]) {
      assert(send === of.send.ms && of.send.ms === of.send.seen - of.send.sent && other === of.other.ms && of.other.ms === of.other.seen - of.other.committed, '样本和它的两端对不上')
      assert(of.send.id && of.other.id && of.send.id !== of.other.id, '样本没有消息编号')
      if (g.read !== 'service') assert(STEPS.every(([a, b]) => Number.isFinite(of.send[a]) && Number.isFinite(of.send[b])), '样本缺中间时刻')
    }
    assert.deepEqual([g.spent.rows.from, g.spent.from.commands], [0, 0], '补完之后仍有积压')
  }
  const waits = s => s.rows.to > 0 && s.to.commands > 0
  assert(!waits(backlog.spent), '积压判据不灵')
  const s = backlog.smoke
  // The first three only warm up. A small sample judges no limit and leaves none out: a fast
  // machine sends much of its small backlog again in the time of those three.
  const counts = g => g.samples.slice(s ? 0 : 3)
  const counted = counts(backlog), during = counted.filter(waits)
  const end = counted.at(-1), gone = [['行', end.rows.to], ['命令', end.to.commands]].filter(([, left]) => !left).map(([name]) => name)
  const more = when => gone.length ? `：${when}之前，这台机器已经补完了${gone.join('和')}，要加大${gone.map(name => name + '数').join('和')}` : ''
  assert(during.length, '没有一个样本取在两队都有积压时' + more('取到样本'))
  const [first, last] = [during[0], during.at(-1)]
  const moved = [first.rows.from - last.rows.to, first.from.commands - last.to.commands]
  assert(moved[0] > 0 && moved[1] > 0, '取样期间两队没有都前进')
  const missing = !s && during.length < NEED
  lines.push(`甲 1 名 agent 收发，乙 ${backlog.count} 名 agent，每人 ${backlog.rows} 行（按一天 ${DAY} 行，是 ${+(backlog.rows / DAY).toFixed(1)} 天的量：样本取完之前不能补完）、${backlog.each} 条命令，共 ${backlog.commands} 条命令。${backlog.read === 'service' ? '量到服务可读' : '量到 ' + backlog.read + ' 画出'}。`,
    `乙从连上到两队补完 ${(backlog.drained / 1000).toFixed(1)} 秒，逐行数、最后一行和每条命令结果都已核对。${s ? '（小样不去掉预热）' : '预热后'}两队积压都在的样本 ${during.length} 个${missing ? `，不足 ${NEED} 个${more('取完样本')}；按缺样报，不给 p95` : ''}。`,
    `取样期间补发 ${moved[0]} 行，写回 ${moved[1]} 条命令。首个样本时还差 ${first.rows.from} 行、${first.from.commands} 条，末个样本后还差 ${last.rows.to} 行、${last.to.commands} 条。`, '',
    '|项|条件|样本|中位数 ms|第 48 个 ms|最慢 ms|目标 / 上限 ms|结果|', '|---|---|---:|---:|---:|---:|---|---|')
  // Samples of item 10 that lean on the tolerance: how many, and by how much at most.
  const early = [['乙在补发', counted], ['无积压', counts(control)]].map(([label, xs]) => {
    const by = xs.map(x => -x.other).filter(ms => ms > 0), most = Math.max(0, ...by)
    assert(most <= CLOCK, `第 10 项有样本早于提交标记 ${most} ms，超过时钟容差 ${CLOCK} ms`)
    return `${label} ${by.length} 个${by.length ? `，最多早 ${most} ms` : ''}`
  })
  let over = false, crossed = false
  for (const [k, [item, name, aim, limit]] of Object.entries(LIMITS)) {
    for (const [label, xs] of [['无积压', counts(control)], ['乙在补发', during]]) {
      const few = s || label !== '无积压' && missing
      if (!xs.length) { lines.push(`|第 ${item} 项 ${name}|${label}|0|||||缺样|`); continue }
      const v = stats(xs.map(x => x[k]), few, LEAST[k])
      const word = few ? (s ? '小样，不判' : '缺样，不判') : v.p95 <= aim ? '达到目标' : v.p95 <= limit ? '在上限内' : '超过上限'
      over ||= word === '超过上限'
      lines.push(`|第 ${item} 项 ${name}|${label}|${xs.length}|${v.中位数}|${few ? '不列' : v.p95}|${v.最慢}|${aim} / ${limit}|${word}|`)
    }
  }
  // Not the condition asked for, but what the user meets once the rows are there: kept in sight.
  const only = counted.filter(x => x.rows.from === 0 && x.to.commands > 0)
  if (only.length) for (const [k, [item, name, aim, limit]] of Object.entries(LIMITS)) {
    const v = stats(only.map(x => x[k]), true, LEAST[k]), past = only.filter(x => x[k] > limit).length
    lines.push(`|第 ${item} 项 ${name}|输出已补完，只剩命令（参考）|${only.length}|${v.中位数}|不列|${v.最慢}|${aim} / ${limit}|${past ? `${past} 个超过上限` : '都在上限内'}|`)
  }
  if (backlog.read !== 'service') {
    lines.push('', `第 8 项一条消息的各段，中位数 / 最慢 ms（只指出时间在哪一段，不说明原因；原始差值，时钟容差 ${CLOCK} ms）：`, '',
      '|段|无积压|两队都在补发|只剩命令（参考）|', '|---|---:|---:|---:|')
    for (const [a, b, name] of STEPS) lines.push(`|${name}|` + [counts(control), during, only].map(xs => {
      if (!xs.length) return ''
      const took = xs.map(x => x.of.send[b] - x.of.send[a]), least = Math.min(...took)
      if (least < -CLOCK) { crossed = true; return `无效：倒序 ${Math.round(-least)} ms` }
      const v = stats(took, true, -CLOCK)
      return `${Math.round(v.中位数)} / ${Math.round(v.最慢)}`
    }).join('|') + '|')
  }
  lines.push('', `第 10 项读到早于提交标记的样本（两个进程的时钟，容差 ${CLOCK} ms，按读到的负值计入）：${early.join('；')}。`)
  lines.push('', `对照：各人为等 ${control.held} ms，消息确实被挡住过，放行后才出现。无积压组量到 ${control.control.send}、${control.control.other} ms，补发组 ${backlog.control.send}、${backlog.control.other} ms。同一台电脑，往返按 0 计，不代表跨机。`)
  return { lines, over, missing, crossed }
}

export function joining(text, count, smoke) {
  const rows = text.trim().split('\n').filter(l => l.startsWith('{')).map(l => JSON.parse(l))
  assert.deepEqual(rows.map(r => r.item + r.agents), ['joining' + count, 'restart' + count], '缺一组')
  const [join, restart] = rows
  assert(join.control[0] >= join.control_hold_ms && join.control_hold_ms > 0, '对照不灵：发出前的等待没有量到')
  assert(restart.control[0] >= 5000, '对照不灵：占着的锁没有量到')
  assert(join.replay?.bytes > 0, '缺首条消息字节数')
  const lines = ['|段|中位数 ms|第 48 个 ms|最慢 ms|人为加时后 ms|', '|---|---:|---:|---:|---:|']
  const table = (names, { columns, samples, control }) => {
    assert.deepEqual(columns, Object.keys(names), '缺列')
    assert(samples.every(s => s.length === columns.length) && (!control || control.length === columns.length), '缺列')
    columns.forEach((c, i) => {
      const v = stats(samples.map(s => s[i]), smoke)
      lines.push(`|${names[c]}|${v.中位数}|${v.p95}|${v.最慢}|${control ? Math.round(control[i]) : ''}|`)
    })
  }
  table({ sent: '开始连入 → 首条消息发出', confirmed: '开始连入 → 收到确认', connected: '开始连入 → 接通', first_work: '开始连入 → 首份工作开始执行' }, join)
  table({ look: '重启时逐目录查旧锁', whole: '重启时打开服务全程' }, restart)
  table({ read: '估算：单独重演读最高启动号', compose: '估算：单独重演组成首条消息' }, join.replay)
  lines.push('', `首条消息约 ${join.replay.bytes} 字节（重演所得）。“估算”两行是连接之外单独重演的，不是实连的分段；实连内部没有拆分。每轮重启一次机器服务，再断一次、连一次。`)
  return lines
}

export function size(s) {
  if (!s.smoke) for (const [k, n] of Object.entries({ project: 6, machine: 4, intent: 1500, line: 3500, task: 30000, finding: 45000, message: 500000, agent: 12000 })) {
    assert(s.count[k] >= n, `${k} 只有 ${s.count[k]}，要 ${n}`)
  }
  assert.equal(s.running.connected, 2, '不是两台在跑')
  assert(s.copy.own > 0 && s.copy.own === s.seed.output_rows, `源文件 ${s.copy.own} 行，生成了 ${s.seed.output_rows} 行`)
  assert(s.copy.behind === 0 && s.copy.wrong === 0 && s.copy.there === s.copy.sent, `历史没有补完：${s.copy.behind} 份没到末尾，应传 ${s.copy.sent} 行，只有 ${s.copy.there} 行`)
  for (const f of [s.main, s.output]) {
    const used = f.items.reduce((n, i) => n + i.bytes, 0)
    assert.equal(used + f.free * f.page, f.bytes, `页数对不上：全库 ${f.bytes}，各表 ${used}，空页 ${f.free}`)
  }
  const added = s.control.items.find(i => i.name === 'control')
  assert(added?.rows === 1000 && added.bytes >= 1_000_000 && added.bytes < 1_500_000, '对照不灵：加进去的一千行没有量到')
  for (const i of s.main.items.filter(i => i.name !== 'sqlite_schema')) assert.deepEqual(s.control.items.find(c => c.name === i.name), i, '对照动了别的表 ' + i.name)
  const mib = n => (n / 1048576).toFixed(2)
  const lines = [`数据集 ${s.profile}，生成 ${Math.round(s.seed.seconds)} 秒。` + Object.entries(s.count).map(([k, n]) => `${k} ${n}`).join('，') + `。输出 ${s.copy.own} 行、${s.copy.files} 份，应传的 ${s.copy.sent} 行都已复制（其余是不传的原始帧）；开跑前有 ${s.copy.before} 份没到末尾。只有两台机器服务在跑。`]
  for (const [name, f, i] of [['主库', s.main, 0], ['输出库', s.output, 1]]) {
    lines.push('', `${name} ${mib(f.bytes)} MiB，空页 ${f.free}。日志另计：运行中 ${mib(s.running.wal[i])} MiB，停机后 ${mib(s.stopped.wal[i])} MiB。`, '',
      '|表或索引|属于|行数|字节|占比|', '|---|---|---:|---:|---:|')
    for (const x of f.items) lines.push(`|${x.name}|${x.type === 'index' ? x.of : ''}|${x.rows}|${x.bytes}|${(100 * x.bytes / f.bytes).toFixed(1)}%|`)
  }
  return lines
}

/** The whole report of a run's directory, and whether every part of it stands. */
export function report(dir) {
  const read = n => readFileSync(join(dir, n), 'utf8'), json = n => JSON.parse(read(n)), there = n => existsSync(join(dir, n))
  const smoke = there('smoke'), lines = there('where') ? [read('where').trim()] : []
  let good = true
  for (const part of PARTS[read('mode').trim()](smoke)) {
    const n = part.split('-')[1]
    lines.push('', '## ' + (part === 'size' ? '一年数据的大小' : part === 'day' ? '乙补发积压，甲照常用' : `连入的两种成本：${n} 个历史 agent`), '')
    try {
      // two.sh says it only after the part's end and clean-up: before that no number counts.
      assert(!there(part + '.failed'), there(part + '.failed') && read(part + '.failed').trim())
      assert(there(part + '.valid'), '没有跑完')
      if (part === 'day') {
        const d = day(json('control.json'), json('backlog.json'))
        good &&= !d.over && !d.missing && !d.crossed
        lines.push(...d.lines)
      } else lines.push(...(n ? joining(read(part + '.jsonl'), Number(n), smoke) : size(json('size.json'))))
    } catch (e) {
      good = false
      lines.push('整组无效：' + String(e.message).split('\n')[0])
    }
  }
  return { text: lines.join('\n').trim() + '\n', good }
}

const [dir, kind, file] = process.argv.slice(2)
if (dir === 'ran') {
  // Says why not, in a line; two.sh keeps it.
  let result
  try { result = JSON.parse(readFileSync(file, 'utf8')) } catch { console.log('用例结果读不了'); process.exit(1) }
  try { ran(kind, result) } catch (e) { console.log(e.message.split('\n')[0]); process.exit(1) }
} else if (dir === 'example') console.log(JSON.stringify(example(kind)))
else if (import.meta.main && dir !== 'check') {
  const { text, good } = report(dir)
  writeFileSync(join(dir, 'summary.zh-CN.md'), text)
  console.log(text)
  if (!good) process.exitCode = 1
}

if (dir === 'check') {
  const left = (rows, commands) => ({ rows: { from: rows + 1, to: rows }, from: { commands: commands + 1 }, to: { commands } })
  const sent = (t, ms, more) => ({ id: 'a' + t, sent: t, asked: t + 1, arrived: t + 2, committed: t + 3, begun: t + 4, answered: t + 5, seen: t + ms, ms, ...more })
  const seen = (t, ms, more) => ({ id: 'b' + t, committed: t, seen: t + ms, ms, ...more })
  const pair = (send, other) => ({ send: send.ms, other: other.ms, of: { send, other } })
  const slow = (x, k, ms) => { x[k] = x.of[k].ms = ms; x.of[k].seen = (k === 'send' ? x.of.send.sent : x.of.other.committed) + ms }
  const g = backlog => ({ read: 'service', smoke: false, backlog, count: 1, each: backlog ? 100 : 0, rows: backlog ? 1000 : 0, commands: backlog ? 100 : 0, held: 700, drained: 9000,
    control: pair(sent(100, 800, { entered: 90, arrived: 105, released: 810, committed: 815 }), seen(2000, 750, { entered: 2010, released: 2720 })), spent: { send: 1, other: 1, rows: { from: 0, to: 0 }, from: { commands: 0 }, to: { commands: 0 } },
    samples: Array.from({ length: 53 }, (_, i) => ({ ...pair(sent(9000 + i * 100, 10 + i), seen(9050 + i * 100, 5)), ...(backlog ? left(900 - i, 90 - i) : left(0, 0)) })) })
  const but = (f, backlog = true) => { const x = [g(false), g(true)]; f(x[Number(backlog)]); return () => day(...x) }
  test('a good pair of groups', () => {
    const r = day(g(false), g(true))
    assert(!r.over && !r.missing && r.lines.some(l => l.includes('|乙在补发|50|37|60|62|')))
  })
  test('a real overrun is kept', () => assert(but(x => x.samples.forEach(s => slow(s, 'send', 501)))().over))
  // Slower than the hold by itself, and never held.
  test('a send that never met the hold', () => assert.throws(but(x => Object.assign(x.control.of.send, { released: 101, entered: 90 })), /没有碰到/))
  test('a read that never met the hold', () => assert.throws(but(x => { x.control.of.other.entered = undefined }), /没有碰到/))
  test('one seen before it was let go', () => assert.throws(but(x => { x.control.of.other.released = 2760 }), /没有碰到/))
  test('one held for a moment only', () => assert.throws(but(x => { x.control.of.send.arrived = 700 }), /只被挡住/))
  test('a time that is not between its ends', () => assert.throws(but(x => { x.samples[9].send++ }), /两端对不上/))
  test('the steps of a message', () => {
    const x = [g(false), g(true)].map(x => ({ ...x, read: 'chromium' }))
    assert(day(...x).lines.some(l => l.startsWith('|→ 消息提交后的标记|1 / 1|1 / 1|')))
    delete x[1].samples[5].of.send.answered
    assert.throws(() => day(...x), /缺中间时刻/)
  })
  test('ends that cross: within the clocks as they are, beyond them no figure', () => {
    const at = ms => { const x = [g(false), g(true)].map(x => ({ ...x, read: 'chromium' })); x[1].samples.forEach(s => { s.of.send.begun = s.of.send.committed - ms }); return day(...x) }
    let r = at(2)
    assert(!r.crossed && r.lines.some(l => l.startsWith('|→ 进行中的时间戳') && l.includes('|-2 / -2|')))
    r = at(6)
    assert(r.crossed && r.lines.some(l => l.startsWith('|→ 进行中的时间戳') && l.includes('|1 / 1|无效：倒序 6 ms|')))
  })
  test('a message read before its commit was marked: within the clocks it counts, beyond them not', () => {
    for (const backlog of [false, true]) {
      const { lines } = but(x => { slow(x.samples[8], 'other', -1); slow(x.samples[9], 'other', -3) }, backlog)()
      assert(lines.some(l => l.includes(`${backlog ? '乙在补发 2 个，最多早 3 ms；无积压 0 个' : '乙在补发 0 个；无积压 2 个，最多早 3 ms'}`)))
      assert.throws(but(x => slow(x.samples[9], 'other', -6), backlog), /早于提交标记 6 ms，超过时钟容差 5 ms/)
    }
    // As read: with most of them below nothing, so is the median.
    assert(but(x => x.samples.slice(3, 40).forEach(s => slow(s, 'other', -1)))().lines.some(l => l.startsWith('|第 10 项 他人提交到显示|乙在补发|50|-1|')))
    assert(day(g(false), g(true)).lines.some(l => l.includes('乙在补发 0 个；无积压 0 个')))
    assert.throws(but(x => slow(x.samples[9], 'send', -1)), /样本缺失或为负/)
  })
  test('the tests that were to run, each passed', () => {
    const but = f => { const x = example('page'); f(x, x.suites[0].specs); return () => ran('page', x) }
    but(() => {})()
    for (const f of [(_, s) => s.pop(), (_, s) => s.push(s[0]), (_, s) => { s[1].title = 'another' }, x => { x.suites = [] }]) assert.throws(but(f), /跑的不是这些用例/)
    for (const f of [s => { s.ok = false }, s => { s.tests[0].status = 'skipped' }, s => { s.tests[0].status = 'flaky' }, s => s.tests[0].results.push({}), s => { s.tests = [] }]) assert.throws(but((_, s) => f(s[1])), /没有通过/)
    assert.throws(but(x => x.errors.push({})), /用例之外/)
  })
  test('another set-up', () => assert.throws(but(x => { x.count = 2 }, false), /配置不同/))
  test('the commands alone are listed too', () => assert(but(x => x.samples.slice(40).forEach(s => { s.rows = { from: 0, to: 0 }; slow(s, 'send', 600) }))().lines.some(l => /只剩命令.*13 个超过上限/.test(l))))
  test('too few with the backlog there', () => assert(but(x => x.samples.slice(20).forEach(s => { s.to.commands = 0 }))().missing))
  test('none with the backlog there', () => assert.throws(but(x => x.samples.forEach(s => { s.to.commands = 0 })), /没有一个样本/))
  // What a rented machine did (Linux, 8 cores): its rows were sent again in the time of three samples.
  const fast = x => {
    const at = [[78515, 59515, 797, 766], [44015, 26015, 738, 708], [17515, 3015, 692, 669], [0, 0, 647, 624], [0, 0, 598, 572], [0, 0, 557, 535]]
    x.samples = x.samples.slice(0, at.length).map((s, i) => ({ ...s, rows: { from: at[i][0], to: at[i][1] }, from: { commands: at[i][2] }, to: { commands: at[i][3] } }))
  }
  test('a small sample whose rows are gone within three samples', () => {
    const x = [g(false), g(true)].map(x => ({ ...x, smoke: true }))
    fast(x[1])
    assert(day(...x).lines.some(l => l.includes('都在的样本 3 个')))
  })
  test('a full run leaves its first three out, whatever they had', () => assert.throws(but(fast), /没有一个样本/))
  test('a queue gone before a sample could be taken: which, and that it takes more', () => {
    assert.throws(but(fast), /取到样本之前.*补完了行，要加大行数/)
    assert.throws(but(x => x.samples.forEach(s => { s.to.commands = 0 })), /取到样本之前.*补完了命令，要加大命令数/)
  })
  test('too few samples: which queue was gone, and that it takes more', () => {
    const line = (...keys) => but(x => x.samples.slice(20).forEach(s => { for (const k of keys) k === 'rows' ? s.rows.to = 0 : s.to.commands = 0 }))().lines.find(l => l.includes('不足 50 个'))
    assert.match(line('rows'), /取完样本之前.*补完了行，要加大行数/)
    assert.match(line('commands'), /补完了命令，要加大命令数/)
    assert.match(line('rows', 'commands'), /补完了行和命令，要加大行数和命令数/)
  })
  test('how many days of rows it is, and why', () => assert(but(x => { x.rows = 540000 })().lines[0].includes('540000 行（按一天 216000 行，是 2.5 天的量：')))
  test('neither queue moved', () => assert.throws(but(x => x.samples.forEach(s => Object.assign(s, left(5, 5), { rows: { from: 5, to: 5 } }))), /没有都前进/))
  test('a sample missing without a backlog', () => assert.throws(but(x => { x.samples.pop() }, false), /样本 49 个/))
  const fifty = n => Array(50).fill(Array(n).fill(1))
  const j = () => [{ item: 'joining', agents: 20, columns: ['sent', 'confirmed', 'connected', 'first_work'], samples: fifty(4), control: [201, 1, 1, 1], control_hold_ms: 200,
    replay: { bytes: 9, columns: ['read', 'compose'], samples: fifty(2) } }, { item: 'restart', agents: 20, columns: ['look', 'whole'], samples: fifty(2), control: [5001, 1] }]
  const joins = (f = () => {}) => { const x = j(); f(x); return () => joining(x.map(r => JSON.stringify(r)).join('\n'), 20) }
  test('the costs of joining, and what is only an estimate', () => assert(joins()().filter(l => l.startsWith('|估算：')).length === 2))
  test('one group missing', () => assert.throws(joins(x => x.pop()), /缺一组/))
  test('another past', () => assert.throws(joins(x => { x[0].agents = 21 }), /缺一组/))
  test('no replay, no bytes', () => { for (const f of [x => { delete x[0].replay }, x => { delete x[0].replay.bytes }]) assert.throws(joins(f), /缺首条消息字节数/) })
  test('a column missing', () => { for (const f of [x => x[0].columns.pop(), x => x[0].replay.samples[3] = [1], x => x[1].control.pop()]) assert.throws(joins(f), /缺列/) })
  test('a lock not waited for', () => assert.throws(joins(x => { x[1].control[0] = 4 }), /对照不灵/))
  const items = [{ name: 'message', type: 'table', of: 'message', bytes: 8192, rows: 3 }]
  const file = { bytes: 8192, page: 4096, free: 0, items }
  const s = { smoke: true, profile: 'x', count: {}, seed: { seconds: 1, output_rows: 9 }, copy: { own: 9, before: 1, behind: 0, wrong: 0, sent: 7, there: 7, files: 2 }, running: { connected: 2, wal: [0, 0] }, stopped: { wal: [0, 0] }, main: file, output: file,
    control: { items: [...items, { name: 'control', rows: 1000, bytes: 1_100_000 }] } }
  test('a size', () => assert(size(s).some(l => l.startsWith('|message|'))))
  test('two connected, the first history not at its end', () => {
    for (const more of [{ behind: 1, there: 3 }, { there: 6, wrong: 1 }]) assert.throws(() => size({ ...s, copy: { ...s.copy, ...more } }), /没有补完/)
    assert.throws(() => size({ ...s, copy: { ...s.copy, own: 8 } }), /源文件 8 行/)
  })
  test('a year that is not one', () => assert.throws(() => size({ ...s, smoke: false, count: { project: 1 } }), /project/))
  test('pages that are nobody\'s', () => assert.throws(() => size({ ...s, main: { ...file, bytes: 900_000 } }), /页数对不上/))
  test('the known rows not seen', () => assert.throws(() => size({ ...s, control: { items } }), /对照不灵/))
  test('a part that failed or is missing is no result, and the others are', () => {
    const at = mkdtempSync(join(tmpdir(), 'tw-check-')), put = (n, x = '') => writeFileSync(join(at, n), typeof x === 'string' ? x : JSON.stringify(x))
    try {
      put('mode', 'linux'); put('smoke'); put('size.json', s); put('size.valid')
      const lines = n => { put(`joining-${n}.jsonl`, j().map(r => JSON.stringify({ ...r, agents: n })).join('\n')); put(`joining-${n}.valid`) }
      lines(20); lines(100)
      put('control.json', g(false)); put('backlog.json', g(true)); put('day.valid')
      assert(report(at).good)
      // Everything written, then a failure: the numbers are there and are not shown.
      put('day.failed', '命令失败，退出码 1')
      let r = report(at)
      assert(!r.good && r.text.includes('整组无效：命令失败，退出码 1') && !r.text.includes('第 8 项') && r.text.includes('|message|'))
      rmSync(join(at, 'day.failed')); rmSync(join(at, 'day.valid'))
      assert(report(at).text.includes('整组无效：没有跑完'))
      put('day.valid'); rmSync(join(at, 'backlog.json')); rmSync(join(at, 'joining-100.jsonl'))
      r = report(at)
      assert(!r.good && r.text.split('整组无效').length === 3 && r.text.includes('估算'))
    } finally { rmSync(at, { recursive: true }) }
  })
}
