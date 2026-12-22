// One group per directory. Keep failed and interrupted runs visible and out
// of the distribution. All three origins use the same clock.
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const [dir, count] = process.argv.slice(2)
const read = path => readFileSync(path, 'utf8').trim()
const rounds = readdirSync(dir).filter(name => name.startsWith('approval-')).map(name => {
  const file = key => join(dir, name, key)
  const meta = existsSync(file('run.json')) && JSON.parse(read(file('run.json')))
  if (existsSync(file('failure.txt'))) return { name, meta, error: read(file('failure.txt')) }
  if (existsSync(file('pending.json'))) return { name, meta, error: '观察中断，未确认同意可用。请求见 pending.json。' }
  if (!existsSync(file('checked.json'))) return { name, meta, error: '未完成校验' }
  return { name, meta, r: JSON.parse(read(file('checked.json'))) }
}).sort((a, b) => a.meta.started - b.meta.started)
const meta = rounds[0]?.meta
const lines = ['# 从卡片首次显示到可以点同意', '']
const failures = []
if (existsSync(join(dir, 'failure.txt'))) failures.push('测试进程异常，详见本组 failure.txt。')
const times = []
const group = m => JSON.stringify([m.mode, m.kind, m.count, m.rows, m.each])
if (meta) {
  const mode = { output: '只补输出', mixed: '命令与输出轮换', continuous: '轮换并持续写入', calibrate: '首帧校准' }[meta.mode]
  lines.push(`${meta.kind === 'tool' ? '普通工具' : '文件改动'}，${mode}。${meta.count ? meta.count + ' 个 agent 各积压 ' + meta.rows + ' 行' : '无积压'}。`,
    `${meta.platform} ${meta.arch}，${meta.cpus} 个逻辑核，${(meta.memory / 2 ** 30).toFixed(1)} GiB，Chromium ${meta.browser}。使用带测试入口的优化构建、模拟程序。`,
    '首次显示和同意可用都由浏览器逐帧采样。首次显示要求卡片中心能命中。暂停让全部积压排在卡片前，模拟积压最多的情形。轮换时写入者响应拒绝通知也会增加输出。',
    '写入校准的两批请求没有交错，批次波动会影响差值，正差只作观测开销的粗略上界，负差不能说明加速。校准未覆盖卡片测试每次记录事件时打开、追加和关闭文件的开销。',
    '有积压时，从发出开场和接通算的两列都含测试主动暂停扫描的时间（加载页面、发消息、等卡片提交），产品不会这样暂停。无积压时从卡片提交算放行。', '')
}
const frames = rounds.map(x => x.r?.frameMs).filter(ms => ms > 0)
if (frames.length) lines.push(`实测每轮平均帧间隔约 ${frames.map(ms => ms.toFixed(1)).join('、')} 毫秒，约 ${frames.map(ms => Math.round(1000 / ms)).join('、')} Hz。采样精度受帧间隔限制，丢帧时更粗。`, '')
else lines.push('未记录帧间隔。以 60 Hz 为例，每帧约 16.7 毫秒。', '')
const calibration = join(dir, 'calibration.json')
if (existsSync(calibration)) {
  const c = JSON.parse(read(calibration))
  lines.push(`独立校准（calibration.json，${c.at}）人为暂停 ${c.blocked.held} 毫秒，实测多等 ${c.extra} 毫秒。`, '')
}
if (rounds.length !== Number(count)) failures.push(`计划 ${count} 次，找到 ${rounds.length} 次。`)
for (const { name, meta: m, r, error } of rounds) {
  if (error || group(m) !== group(meta) || !Number.isFinite(r.seconds)) {
    failures.push(`${name}　${error || '条件或计时不符'}`)
    continue
  }
  times.push(r.seconds)
  lines.push(`## 第 ${times.length} 次，等待 ${r.seconds} 秒`, '',
    `本轮含准备与停止共 ${r.elapsedMs / 1000} 秒。卡片提交时前面有 ${r.backlog} 条命令。首次显示及可以同意时分别已写回 ${r.savedAtPaint}、${r.savedAtReady} 条结果。`,
    `请求前该 agent 有 ${r.prior.n} 行、正文 ${r.prior.bytes} 字节。卡片提交后、原文到达前该 agent 提交了 ${r.ahead} 页。期间有积压的 agent 中实际轮到 ${r.agents} 个，含其他输出共 ${r.allAgents} 个。`)
  if (m.settings) {
    for (const [db, values] of Object.entries(m.settings)) {
      lines.push(`- ${db} 写连接　${Object.entries(values).map(([k, v]) => k + '=' + v).join('，')}`)
    }
  } else lines.push('本轮未记录写连接设置。')
  if (r.toCentreMs !== undefined) lines.push(`卡片进入视口至中心可命中相隔 ${r.toCentreMs} 毫秒。`)
  const turns = ({ count, longest }) => `${count} 次（最长连续 ${longest} 次）`
  lines.push(`截至请求原文写入，选择命令 ${turns(r.choices.command)}、输出页 ${turns(r.choices.page)}、Compare ${turns(r.choices.compare)}。`)
  if (r.supply) lines.push(`另连续写入 ${r.supply.count} 条，其中 ${r.supply.gaps.length} 条直接收到最终答复。供给结束时${r.supply.beforeEnd ? '已经' : '尚未'}可以同意。`)
  lines.push('', '| 事件（毫秒） | 从发出开场算 | 从接通算 | 从放行算 |', '|---|---:|---:|---:|')
  for (const [key, label] of Object.entries({
    opening: '开始连接前', 'opening-sent': '发出开场', bound: '完成绑定', confirmed: '收到开场确认', connected: '接通',
    card: '卡片提交', release: '放行', first: '首次显示', copied: '请求原文写入', change: '文件改动写入',
    ready: '可以同意', supplyStart: '开始持续写入', supplyEnd: '结束持续写入', decided: '主库答复最后一条命令', stored: '本机写回最后一条结果',
  })) {
    if (key in r.fromConnectedMs) lines.push(`| ${label} | ${r.fromOpeningSentMs[key]} | ${r.fromConnectedMs[key]} | ${r.fromReleaseMs[key]} |`)
  }
  lines.push('', `原始记录在 \`${name}\`。负数表示发生在计时起点之前。`, '')
}
if (failures.length || !times.length) {
  lines.splice(2, 0, '**本组无效，未计算分布。**', ...failures, '')
  process.exitCode = 1
} else {
  times.sort((a, b) => a - b)
  lines.splice(2, 0, `有效 ${times.length} 次，等待中位数为 ${times[Math.floor(times.length / 2)]} 秒，范围 ${times[0]} 到 ${times.at(-1)} 秒。`, '')
}
if (existsSync(join(dir, 'wall-seconds'))) lines.push(`整组实耗 ${read(join(dir, 'wall-seconds'))} 秒，含启动、造数、补发、检查与收尾。`)
writeFileSync(join(dir, 'summary.zh-CN.md'), lines.join('\n') + '\n')
console.log(lines[2])
