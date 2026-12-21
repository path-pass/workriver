import assert from 'node:assert/strict'
import { test } from 'node:test'
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { checkSettings } from './resend.mjs'

function traffic(s, events) {
  const { heads, rows, begin, received, seq, close, pairs } = s
  const all = k => events.filter(e => e[1] === k)
  const mark = (k, id) => {
    const hits = all(k).filter(e => e[2] === id)
    assert.equal(hits.length, 1, k + ' ' + id)
    return +hits[0][0]
  }
  const kept = mark('kept')
  const stored = all('stored-answer')
  const final = +stored.at(-1)[0]
  assert.deepEqual(all('saved').map(e => +e[2]), Array.from({ length: seq }, (_, i) => i + 1))
  assert.equal(stored.length, seq)
  assert(begin <= kept && kept <= received && received < final)
  assert(mark('data-committed', String(seq)) <= final)
  const ahead = seq - 1 - events.slice(0, events.indexOf(all('kept')[0])).filter(e => e[1] === 'stored-answer').length
  assert(ahead > 0 && ahead < seq - 1)
  assert.equal(mark('closing', close.id), close.commit)
  assert.equal(mark('close', 'close:' + close.id) - close.commit, close.ms)
  assert(close.commit >= begin && close.ms >= 0)
  let last = begin
  for (const { id, start, own, progress, otherSession: other } of pairs) {
    assert(start >= last && own >= 0 && progress >= own && mark('message', id) <= start + progress)
    assert.equal(other.at - mark('message', other.id), other.ms)
    assert(other.ms >= 0 && other.at >= start + progress)
    last = other.at
  }
  const pages = all('copy').filter(e => e[2] in heads && +e[3] > heads[e[2]] - rows)
  const lag = at => Object.entries(heads).reduce((n, [id, head]) => {
    const page = pages.findLast(e => e[2] === id && +e[0] <= at)
    return n + (page ? Math.max(0, head - Number(page[3])) : rows)
  }, 0)
  const first = (pairs[3] ?? pairs[0]).start
  const inside = e => +e[0] > first && +e[0] < last
  const moved = pages.filter(inside).length, answers = stored.filter(inside).length
  assert(+pages[0][0] <= begin && lag(last) > 0 && !lag(Infinity) && +stored.at(-2)[0] > last, 'no overlap')
  assert(moved && answers && lag(first) > lag(last), 'no progress')
  return { ahead, numberMs: received - begin, finalMs: final - begin, closeMs: close.ms,
    behindAtKeep: lag(kept), behindAtClose: lag(close.commit), behindAtPaint: lag(last),
    behindAtResult: lag(final), pages: moved, answers }
}

const dir = process.argv[2]
if (dir === 'check') {
  const pair = { start: 10, own: 1, progress: 3, id: 'mine', otherSession: { id: 'reply', at: 16, ms: 2 } }
  const s = { heads: { a: 100 }, rows: 100, begin: 5, received: 9, seq: 4, close: { id: 'c', commit: 7, ms: 1 }, pairs: [pair] }
  const events = ['1 copy a 10', '2 stored-answer', '3 saved 1', '6 kept', '7 closing c', '8 close close:c', '11 message mine', '12 copy a 20', '13 stored-answer', '13 saved 2', '14 message reply', '17 copy a 100', '18 stored-answer', '18 saved 3', '19 data-committed 4', '20 stored-answer', '20 saved 4'].map(x => x.split(' '))
  test('queue, lag, reply and close', () => assert.deepEqual(traffic(s, events),
    { ahead: 2, numberMs: 4, finalMs: 15, closeMs: 1, behindAtKeep: 90, behindAtClose: 90, behindAtPaint: 80, behindAtResult: 0, pages: 1, answers: 1 }))
  test('already caught up', () => assert.throws(() => traffic(s, events.map(e => e[0] === '17' ? ['15', ...e.slice(1)] : e)), /overlap/))
  test('no progress inside the interval', () => assert.throws(() => traffic(s, events.filter(e => e[0] !== '12')), /progress/))
  test('progress only during warmups', () => assert.throws(() => traffic(s, events.map(e =>
    e[0] === '12' ? ['8', ...e.slice(1)] : e)), /progress/))
  test('wrong message on screen', () => assert.throws(() => traffic(s, events.filter(e => e[2] !== 'reply')), /reply/))
  test('close never written', () => assert.throws(() => traffic(s, events.filter(e => e[1] !== 'close')), /close/))
}
else {
  const file = name => readFileSync(join(dir, name), 'utf8').trim()
  const calibration = JSON.parse(file('calibration.json'))
  assert(calibration.mismatch === 'rejected' && calibration.blocked.held > 0)
  const events = file('events').split('\n').map(s => s.split(' '))
  const { pairs, smoke, settings, platform, release, arch, cpus, memory, browserName, count, rows, each, commands, expected, ...sample } = JSON.parse(file('traffic.json'))
  assert.deepEqual(commands, expected)
  assert.equal(commands.length, count * each + 1)
  assert.equal(sample.seq, commands.length)
  assert.equal(Object.keys(sample.heads).length, count)
  assert.equal(pairs.length, smoke ? 4 : 53)
  checkSettings(settings, platform)
  const x = traffic({ ...sample, rows, pairs }, events)
  const lines = [JSON.stringify({ platform, release, arch, cpus, memory, browserName, settings, count, rows, each }),
    count + ' 人，每人 ' + rows + ' 行、' + each + ' 条命令。三次预热，随后 ' + (pairs.length - 3) + ' 对。墙钟 ' + file('wall-seconds') + ' 秒。',
    '两队积压都要持续到末次首绘。Linux 两次因输出提前追平而无效（追平 / 末次首绘）：6 × 18,000 行为 3.419 / 6.278 秒，20 × 216,000 行为 115.409 / 122.975 秒。',
    '预热后首次发送至末次首绘间补发输出 ' + x.pages + ' 页，写回 ' + x.answers + ' 条结果。',
    '新命令留存时前方 ' + x.ahead + ' 条，收到编号 ' + x.numberMs + ' ms，本机写回结果 ' + x.finalMs + ' ms。关闭提交到写完 sidecar ' + x.closeMs + ' ms。',
    '留存、关闭提交、末次首绘、结果写回时，输出分别落后 ' + [x.behindAtKeep,x.behindAtClose,x.behindAtPaint,x.behindAtResult].join('、') + ' 行。']
  for (const [item, limit, get] of [[6,200,p => p.own], [7,300,p => p.progress], [9,1000,p => p.otherSession.ms]]) {
    const values = pairs.slice(3).map(get).sort((a,b) => a-b)
    lines.push('第 ' + item + ' 项 ' + (smoke ? '小样本 ' + values[0] : 'p95 ' + values[47]) + ' ms，上限 ' + limit + ' ms。')
    if (!smoke && values[47] > limit) process.exitCode = 1
  }
  lines.push(process.exitCode ? '结论：未通过' : '结论：通过')
  console.log(lines.join('\n'))
  writeFileSync(join(dir, 'summary.zh-CN.md'), lines.join('\n\n') + '\n')
}
