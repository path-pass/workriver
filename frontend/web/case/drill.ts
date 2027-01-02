// One Chromium page on the manager's computer. Only the test account logs in over SSH.
import { chromium, expect as check, type Locator } from '@playwright/test'
import assert from 'node:assert/strict'
import { execFile, spawn, spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { hands } from './hands.ts'
import type { Agent, IntentLine, IntentOne, Machine, ProjectLine, ProjectMerge, TaskRow } from '../src/next/api/wire'
import type { Story } from './fixture'

process.umask(0o077)
const [work, out, v0, v1] = process.argv.slice(2)
assert(work && out && v0 && v1 && v0 !== v1 && [v0, v1].every(v => /^[\d.]+$/.test(v)))
const guest = resolve(import.meta.dirname, '../../../crates/workriver-sidecar/tests/accept/machine/guests.py')
const admin = (action: string) => new Promise<string>((done, fail) => {
  execFile('python3', ['-I', '-B', guest, work, action], { timeout: 660_000 }, (error, stdout, stderr) => {
    if (!error) return done(stdout.trim())
    console.error(error.message)
    fail(Error(action + ' ' + (stderr.trim().split('\n').at(-1) || error.code)))
  })
})
const hosts = ['A', 'B', 'C'] as const
type Host = typeof hosts[number]
const ssh = ['-F', join(work, 'config')]
const file = (name: string) => join(work, name)
const read = (name: string) => readFileSync(file(name), 'utf8').trim()
const save = (name: string, text: string) => writeFileSync(file(name), text)
const stepFile = 'step'
const first = existsSync(file(stepFile)) ? read(stepFile) : 'install'
if (!existsSync(file('password'))) save('password', randomUUID())
const password = read('password')
mkdirSync(out, { recursive: true })
const log = (line: string) => {
  const text = new Date().toISOString() + ' ' + line.split('Browser logs:')[0]!
    .replaceAll(password, '***').replaceAll(work, '<work>').replaceAll(token || password, '***')
    .replaceAll(resolve(import.meta.dirname, '../../..'), '<repo>')
    .replace(/arn:\S+|\b\d{12}\b|ssh-ed25519 \S+|i-[\da-f]{17}/g, '***')
  console.log(text)
  appendFileSync(join(out, 'timeline.txt'), text + '\n')
}
const now = () => performance.now()
const elapsed = (start: number) => Math.round(now() - start)
function on(h: Host, cmd: string, input?: Buffer | string, refused = false, timeout = 360_000) {
  const r = spawnSync('ssh', [...ssh, h, 'set -eo pipefail; ' + cmd], { input, encoding: 'utf8', timeout })
  const said = r.stdout?.trim() ?? ''
  if (refused ? r.status !== 1 || !/Nothing is changed/.test(said + r.stderr) : r.status !== 0) {
    throw Error(h + ' ' + cmd.slice(0, 90) + ' ' + (r.error ?? r.status) + ' ' + (said + r.stderr).slice(-600))
  }
  return said
}
const service = 'systemctl --user'
const units = (h: Host) => h === 'A' ? ['workriver-data', 'workriver-machine'] : ['workriver-machine']
const origin = 'http://127.0.0.1:48161'
const browser = await chromium.launch()
const session = file('session.json')
const context = await browser.newContext({ locale: 'en-US', viewport: { width: 1440, height: 960 },
  storageState: existsSync(session) ? session : undefined, permissions: ['clipboard-read', 'clipboard-write'] })
const page = await context.newPage()
page.setDefaultTimeout(60_000)
const expect = check.configure({ timeout: 20_000 })
const { left, right, dialog, choose, project, delegate } = hands(page)
const shot = (name: string) => page.screenshot({ path: join(out, name + '.png') })
const poll = (what: string, f: () => Promise<boolean>, timeout = 240_000) =>
  expect.poll(f, { message: what, timeout, intervals: [100, 250, 500] }).toBe(true)
let tunnel: ReturnType<typeof spawn> | undefined
async function forward() {
  tunnel = spawn('ssh', [...ssh, '-N', '-oExitOnForwardFailure=yes', '-L', '127.0.0.1:48161:127.0.0.1:48160', 'A'])
  await poll('the page over the forward', async () => {
    assert(tunnel?.exitCode === null, 'SSH forward ended')
    return fetch(origin, { signal: AbortSignal.timeout(3000) }).then(r => r.ok, () => false)
  })
  await page.goto(origin + '/machines')
}
let token: string | null
async function api(path: string) {
  token ??= await page.evaluate(() => localStorage.getItem('workriver.session'))
  const r = await fetch(origin + '/api/' + path, { headers: { authorization: 'Bearer ' + token, connection: 'close' }, signal: AbortSignal.timeout(30_000) })
  if (!r.ok) throw Error(path + ' ' + r.status)
  return r.json()
}
const machines = async (): Promise<Machine[]> => (await api('machines')).items
const online = () => poll('all three connected', async () => (await machines()).filter(m => m.connected).length === 3)
const notes = async (): Promise<ProjectLine> => (await api('projects')).items[0]
const intents = async (): Promise<IntentLine[]> => (await api('projects/' + (await notes()).id + '/sidebar')).items
const intent = async (n: number) => (await intents()).find(i => i.no === n)!
const live = async (): Promise<Agent[]> => (await api('agents?state=live&project=' + (await notes()).id)).items
const lead = async (n: number) => {
  const id = (await intent(n)).id
  return (await live()).find(a => a.role === 'teamlead' && a.intent === id)!
}
const card = (id: string) => page.locator('[data-machine-card="' + id + '"]')
const machinesPage = () => page.goto(origin + '/machines')
async function copy(button: Locator) {
  await page.evaluate(() => navigator.clipboard.writeText(''))
  await button.click()
  let command = ''
  await poll('page command', async () => !!(command = await page.evaluate(() => navigator.clipboard.readText())))
  assert(command.includes('/install.sh'))
  return command
}
function version(h: Host, v: string) {
  const path = '/home/drill/workriver/' + v + '/linux-arm64'
  assert.equal(on(h, 'readlink workriver/bin'), path)
  for (const u of units(h)) {
    assert.equal(on(h, 'readlink /proc/$(systemctl --user show -P MainPID ' + u + ')/exe'), path + '/workriver')
  }
  const running = on(h, 'workriver/bin/workriver --version')
  log(h + ' running ' + running)
  assert(running.endsWith(' ' + v))
}
async function install() {
  for (const h of hosts) {
    const word = h === 'C' ? 'three' : 'two'
    const story: Story = { drill: h, repository: 'notes', remote: 'A:/home/drill/notes.git', files: {}, holds: [],
      title: word, task: 'Add ' + word, text: 'Append ' + word, gate: 'Read notes', look: 'Check the new line',
      led: true, change: 'echo ' + word + ' >> notes.txt && git add notes.txt', check: 'cat notes.txt',
      asks: false, delivered: 'Added ' + word, done: 'Checked and merged' }
    on(h, 'mkdir -p case workriver .local/bin; cat >case/story.json', JSON.stringify(story))
    if (h === 'B') on(h, 'cat >.local/bin/git; chmod +x .local/bin/git', `#!/bin/bash
case " $* " in
  *" push --porcelain --no-verify "*) op=push ;;
  *" commit -m "*|*" commit -qm "*) op=commit ;;
  *) exec /usr/bin/git "$@" ;;
esac
read -r start _ </proc/uptime
/usr/bin/git "$@" || exit $?
read -r end _ </proc/uptime
echo "$op $start $end" >>/home/drill/case/git-times
`)
    on(h, 'cat >case/claude.mjs', stripTypeScriptTypes(readFileSync(join(import.meta.dirname, 'claude.ts'), 'utf8')))
    on(h, 'cat >.local/bin/claude; chmod +x .local/bin/claude; node --version; git --version',
      '#!/bin/sh\nexec node "/home/drill/case/claude.mjs" "/home/drill/case" "$@"\n')
  }
  if (on('A', service + ' -q is-active workriver-machine && ' + service + ' -q is-active workriver-data || echo install')) {
    for (const v of [v0, v1]) on('A', 'tar xz -C workriver', readFileSync(file(v + '.tgz')))
    const bin = 'workriver/' + v0
    on('A', 'test -e d/workriver.json || ' + bin + '/linux-arm64/workriver init --name Alpha --data "$HOME/d" --page-port 48160')
    on('A', 'echo y | ' + bin + '/install.sh --data "$HOME/d"')
  }
  version('A', v0)
  on('A', 'script -qec "workriver/bin/workriver account password drill --data $HOME/d" /dev/null', password + '\n' + password + '\n')
  await forward()
  await page.getByLabel('Account name').fill('drill')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button', { name: 'Sign in' }).click()
  await left.getByRole('button', { name: 'Machines' }).click()
  await context.storageState({ path: session })
}
async function add(h: Host) {
  const name = h === 'B' ? 'Bravo' : 'Charlie'
  if (!existsSync(file(h + '.join')) && (await machines()).some(m => m.name === name)) {
    await page.getByRole('button', { name: 'Settings of ' + name }).click()
    save(h + '.join', await copy(page.getByRole('button', { name: 'Copy the command that joins it' })))
  }
  if (!existsSync(file(h + '.join'))) {
    await page.locator('[data-add-machine]').click()
    await page.getByRole('dialog').getByLabel('Name', { exact: true }).fill(name)
    await page.getByRole('dialog').getByLabel('The name you use there to ssh').fill('A')
    await page.getByRole('dialog').getByRole('button', { name: 'Add' }).click()
    const made = page.locator('[data-made]').filter({ hasText: name })
    save(h + '.join', await copy(made.getByRole('button', { name: 'Copy the command that joins it' })))
  }
  on(h, 'if ! ' + service + ' -q is-active workriver-machine; then ' + read(h + '.join') + ' --data "$HOME/d"; fi')
  version(h, v0)
  await poll(name, async () => (await machines()).some(m => m.name === name && m.connected))
}
async function upgrade(h: Host) {
  await machinesPage()
  if (on(h, 'readlink workriver/bin').includes('/' + v0 + '/')) {
    const command = h === 'A' ? 'workriver/' + v1 + '/install.sh --data "$HOME/d"' :
      await copy(page.getByRole('button', { name: 'Copy the command that brings ' + (h === 'B' ? 'Bravo' : 'Charlie'), exact: false }))
    // ssh in the page's command reads stdin too. Give only the installer the answer.
    const answer = (s: string) => command.replace(/(\S+\/install.sh)/, 'echo ' + s + ' | $1')
    on(h, answer('n'), undefined, true)
    version(h, v0)
    on(h, answer('y'))
  }
  version(h, v1)
  await online()
  const ids = (await machines()).map(m => m.id).sort()
  assert.deepEqual(ids, JSON.parse(read('ids')))
  log(h + ' kept ' + ids.join(' '))
}

async function mark() {
  await machinesPage()
  await online()
  save('ids', JSON.stringify((await machines()).map(m => m.id).sort()))
  for (const m of await machines()) {
    if (m.harnesses.length) continue
    const c = card(m.id)
    await c.waitFor()
    if (await c.getAttribute('data-open') === null) await c.locator('button[aria-expanded]').first().click()
    await c.getByRole('button', { name: 'Add harness' }).click()
    const add = dialog('Add a harness to ' + m.name)
    await add.getByRole('checkbox', { name: 'Claude Code' }).check()
    await expect(add.getByRole('textbox', { name: 'Path to Claude Code' })).toHaveValue('/home/drill/.local/bin/claude')
    await add.getByRole('button', { name: 'Confirm' }).click()
    await c.getByRole('table').waitFor()
  }
}
async function systemd() {
  for (const h of hosts) {
    for (const unit of units(h)) {
      const ids = on(h, [
        'u=' + unit, 'pid() { systemctl --user show -P MainPID "$u"; }',
        'systemctl --user is-enabled -q "$u"', 'a=$(pid)', 'systemctl --user stop "$u"',
        'test "$(pid)" = 0 && test ! -d /proc/$a || exit 1', 'systemctl --user start "$u"', 'b=$(pid)',
        'systemctl --user restart "$u"', 'systemctl --user is-active -q "$u"', 'echo "$a $b $(pid)"',
      ].join('\n'))
      assert.equal(new Set(ids.split(' ')).size, 3)
      log(h + ' ' + unit + ' MainPID ' + ids)
    }
    assert.equal(on(h, 'loginctl show-user drill -p Linger'), 'Linger=yes')
    version(h, v1)
  }
  tunnel?.kill()
  await admin('linger')
  await forward()
  await online()
  assert((await machines()).every(m => m.version === v1 && m.harnesses.some(k => k.version === '2.1.340')))
}
const child = 'test -S d/link.sock && pgrep -u "$(id -u)" -f "^ssh .*d/link[.]sock:.*api[.]sock"'
async function reconnect() {
  for (const h of ['B', 'C'] as const) for (let i = 0; i < 2; i++) {
    assert.equal(on(h, 'ssh -S none A "command -v git-receive-pack >/dev/null" 2>&1'), '')
  }
  const b = on('B', child), c = on('C', child)
  assert.match(b, /^\d+$/)
  const t = now()
  on('B', child + ' | grep -x ' + b + '; kill ' + b)
  await poll('B forward replaced', async () => on('B', '(' + child + ') || true').match(/^\d+$/)?.[0] !== undefined && on('B', child) !== b)
  await online()
  assert.deepEqual((await machines()).map(m => m.id).sort(), JSON.parse(read('ids')))
  assert.equal(on('C', child), c)
  log('B SSH ' + b + ' -> ' + on('B', child) + ' online ' + elapsed(t) + ' ms, C ' + c)
}
const address = 'A:/home/drill/notes.git'
async function teams() {
  on('A', 'if ! test -d notes.git; then git init -q -b main seed; cd seed; echo one > notes.txt; git add notes.txt; git -c user.name=Case -c user.email=case@example.invalid commit -qm one; git clone -q --bare . ../notes.git; fi')
  if (!(await notes())) await project('Notes', 'notes', async add => {
    await choose(add, 'Source', 'A remote address')
    await add.getByRole('textbox', { name: 'Address' }).fill(address)
  }, address)
  else await openProject()
  for (const [n, word, host] of [[1, 'Two', 'Bravo'], [2, 'Three', 'Charlie']] as const) {
    if (!(await intent(n))) await delegate('i' + n, word, 'Add ' + word, host)
  }
}
async function openProject() {
  await page.goto(origin + '/p/' + (await notes()).id)
}
async function open(n: number) {
  await openProject()
  await left.getByRole('button', { name: new RegExp('^i' + n + ' ') }).click()
  await expect(right).toContainText('intent channel')
}
async function tell(n: number, text: string, who = 'teamlead') {
  await open(n)
  const to = right.locator('[data-recipient-chip]')
  if (!(await to.innerText()).includes(who)) {
    await to.click()
    await page.locator('[data-picker] [data-pick]').filter({ hasText: who }).click()
  }
  const box = right.locator('[data-box]')
  await box.fill(text)
  const t = now()
  await box.press('ControlOrMeta+Enter')
  return t
}
async function ready(n: number) {
  await poll('both agents idle on intent ' + n, async () => {
    const id = (await intent(n))?.id
    const team = (await live()).filter(a => a.intent === id)
    return team.length === 2 && team.every(a => a.state === 'idle') &&
      (await api('intents/' + id + '/tasks')).items[0]?.state === 'doing'
  }, 360_000)
}
const lineOf = async (n: number) => ((await api('intents/' + (await intent(n)).id)) as IntentOne).lines![0]!
async function push(n: number, label: string, change?: string) {
  const h = n === 1 ? 'B' : 'C'
  const line = await lineOf(n)
  const git = 'git -C ' + line.worktree
  const mirror = 'git --git-dir=d/mirror/' + line.repository + '.git'
  const ref = 'refs/workriver/lines/' + line.id
  const before = on(h, git + ' rev-parse HEAD')
  if (change && !on(h, git + ' ls-files ' + change)) {
    await tell(n, 'Add ' + change + '.', 'w-impl')
    await poll('commit ' + change, async () => on(h, git + ' rev-parse HEAD') !== before)
  }
  const head = on(h, git + ' rev-parse HEAD')
  const base = on(h, git + ' merge-base HEAD main')
  await poll('head and base arrived', async () => {
    assert((await machines()).every(m => m.connected), 'lost connection during push')
    return on('A', mirror + ' show -s --format=%P ' + ref + ' 2>/dev/null || true') === head + ' ' + base
  }, 900_000)
  await poll('page copy current', async () => (await api('lines/' + line.id + '/code')).copy.current)
  const diff = await api('lines/' + line.id + '/diff')
  assert.deepEqual([diff.to, diff.from], [head, base])
  log(label + ' ' + ref + ' ' + head + ' ' + base + ' ' + on('A', mirror + ' count-objects -v | grep size'))
  const stamp = 'date +%s%3N -r '
  const commit = Number(on(h, stamp + '$(' + git + ' rev-parse --path-format=absolute --git-path logs/HEAD)'))
  const refTime = Number(on('A', stamp + 'd/mirror/' + line.repository + '.git/' + ref))
  log('HEAD and mirror ref mtime ' + commit + ' ' + refTime + ' delta ' + (refTime - commit) + ' ms' + (commit > refTime ? ' (invalid clocks)' : ''))
  if (h === 'B') {
    const times = on(h, `awk '/^commit/{c=$3} /^push/{print $0, "duration", $3-$2, "s, since last commit", $3-c, "s"}' case/git-times`)
    assert(times, 'no push recorded')
    log(label === 'first' ? times : times.split('\n').at(-1)!)
  }
  await open(n)
  await page.getByRole('tab', { name: 'Code' }).click()
  await page.locator('[data-diff-file]').first().waitFor()
}
const roundTrip = (n: number) => Number(on(n === 1 ? 'B' : 'C', `node -e 'const net=require("net"), t=performance.now(), s=net.connect(22,process.argv[1],()=>{console.log((performance.now()-t).toFixed(1));s.end()})' "$(ssh -G A 2>/dev/null | awk '/^hostname /{print $2}')"`))
async function timing(n: number, rtt = roundTrip(n)) {
  const probe = now()
  await machines()
  const tunnelRequest = elapsed(probe)
  const sample = Date.now() % 1_000_000_000
  const t = await tell(n, 'Time ' + sample)
  await right.locator('[data-state="in_progress"]').first().waitFor()
  const mark = elapsed(t)
  await right.getByRole('button', { name: new RegExp('i' + n + ' channel') }).click()
  await right.locator('[data-message]').filter({ hasText: 'Reply ' + sample }).first().waitFor()
  const displayed = Date.now()
  const chat = await api('chat?place=intent:' + (await intent(n)).id)
  const written = chat.messages.findLast((m: { text: string }) => m.text === 'Reply ' + sample).created_at
  const delay = displayed - Date.parse(written)
  log('intent ' + n + ' TCP RTT ' + rtt + ' ms, tunnel request (about 2 round trips) ' + tunnelRequest + ' ms, send to in progress ' + mark +
    ' ms, written ' + written + ' visible ' + displayed + ' delay ' + delay + ' ms')
}

const waitFile = (h: Host, name: string) => on(h, 'timeout 900 bash -c "until test -e case/' + name + '; do sleep .2; done"', undefined, false, 960_000)
async function offline(kind: 'Link' | 'Data') {
  const link = kind === 'Link'
  const baseline = kind + '.generations'
  if (!existsSync(file(baseline))) save(baseline, JSON.stringify((await live()).map(({ id, generation }) => ({ id, generation }))))
  const before = JSON.parse(read(baseline))
  const a = await lead(1)
  const output = () => api('agents/' + a.id + '/output')
  const previous = (await output()).items.at(-1)?.seq
  const made = (stage: string) => on('B', 'test ! -e case/' + kind + '.' + stage + ' || echo yes')
  if (!made('ready')) await tell(1, kind)
  waitFile('B', kind + '.ready')
  let last = 0, rtt = 0
  const restore = async () => {
    if (link) return Number(await admin('restore'))
    const start = Date.now()
    on('A', service + ' start workriver-data')
    return start
  }
  const resume = made('sent')
  if (resume) log('verify existing ' + kind + ', timing invalid')
  try {
    if (!resume) {
      if (link) {
        await admin('drop')
        await machinesPage()
        await poll('B disconnected', async () => (await machines()).some(m => m.name === 'Bravo' && !m.connected))
      } else {
        on('A', service + ' stop workriver-data')
        assert(await fetch(origin).then(() => false, () => true), 'page still reachable')
        await sleep(3000)
      }
      await shot(kind + '-down')
      on('B', 'touch case/' + kind + '.go')
      waitFile('B', kind + '.sent')
    }
    const numbers = on('B', 'grep "^kept on this machine" case/claude.log | tail -' + (link ? 2 : 1))
    log(numbers)
    if (link) rtt = roundTrip(2)
    await sleep(500)
    last = Number(on('B', `node -e 'console.log(new (require("node:sqlite").DatabaseSync)("d/agents/${a.id}/output.sqlite", {readOnly:true}).prepare("select max(seq) s from event").get().s)'`))
    assert.equal(numbers.split('\n').filter(x => x.includes('as number')).length, link ? 2 : 1)
  } catch (error) {
    await restore()
    throw error
  }
  const [start, seen] = await Promise.all([restore(), watch()])
  if (!resume) {
    assert(start, 'missing restore timestamp')
    log(kind + ' restored ' + start + ' online ' + seen + ' restore to online ' + (seen - start) + ' ms')
  }
  const after = await live()
  log('generations ' + after.map(a => a.id + '/' + a.generation).join(' '))
  for (const old of before) assert.equal(after.find(x => x.id === old.id)?.generation, old.generation)
  await open(1)

  async function watch() {
    if (!link) await poll('A serves again', async () => fetch(origin).then(r => r.ok, () => false))
    await online()
    const seen = Date.now(), onlineAt = now()
    const traffic = async () => {
      if (!link || resume) return
      log('output gap at reconnect ' + (last - (await output()).items.at(-1)?.seq))
      await timing(2, rtt)
      const remaining = last - (await output()).items.at(-1)?.seq
      log('replay ' + (last - previous) + ' rows, ' + remaining + ' remaining after traffic')
    }
    const caughtUp = poll('kept writes and output arrived', async () => {
      const messages = (await api('chat?place=intent:' + a.intent)).messages
      const kept = messages.filter((m: { text: string }) => m.text.startsWith(kind + ' kept '))
      if (kept.length !== (link ? 2 : 1)) return false
      for (const [i, m] of kept.entries()) assert.equal(m.text, kind + ' kept ' + (i + 1))
      const rows = await output()
      return rows.items.at(-1)?.seq === last && JSON.stringify(rows).includes('offline ' + kind)
    })
    await Promise.all([traffic(), caughtUp.then(() => log(kind + ' output matched through ' + last + ' online to caught up ' + elapsed(onlineAt) + ' ms'))])
    return seen
  }
}
async function deliver(n: number) {
  const id = (await intent(n)).id
  if (!(await live()).some(a => a.intent === id && a.role === 'worker')) return
  const start = await tell(n, 'Deliver it.', 'w-impl')
  await poll('worker delivered and closed', async () => (await api('needs')).gates.some((g: { intent: string }) => g.intent === id)
    && !(await live()).some(a => a.intent === id && a.role === 'worker'))
  log('intent ' + n + ' delivery requested to worker closed ' + elapsed(start) + ' ms')
}
async function outage() {
  const id = (await intent(2)).id
  const before = (await live()).filter(a => a.intent === id)
  const tree = (await lineOf(2)).worktree
  const head = () => on('C', 'git -C ' + tree + ' rev-parse HEAD')
  const sha = head()
  const cut = async () => (await api('needs')).cut_off.some((m: Machine) => m.name === 'Charlie')
  on('C', service + ' stop workriver-machine')
  const start = now()
  try {
    await poll('C disconnected', async () => (await machines()).some(m => m.name === 'Charlie' && !m.connected))
    await deliver(1)
    await poll('C under Needs you', cut, 175_000)
    await right.getByRole('tab', { name: 'Needs you' }).click()
    await right.getByText(/Charlie/).first().waitFor()
    await shot('C-needs')
    await sleep(Math.max(0, 180_000 - elapsed(start)))
  } finally {
    on('C', service + ' start workriver-machine')
  }
  await online()
  await ready(2)
  assert(!(await cut()))
  const after = await live()
  assert.equal(before.length, 2)
  for (const a of before) {
    const next = after.find(b => b.id === a.id)?.generation
    log('C ' + a.role + ' ' + a.id + ' ' + a.generation + ' -> ' + next)
    assert.equal(next, a.generation + 1)
  }
  assert.equal(head(), sha)
  log('C HEAD unchanged ' + sha)
}
const merges = async (): Promise<ProjectMerge[]> => (await api('projects/' + (await notes()).id + '/merges')).items
/** The user's word to gate `no` of intent `n` once it waits, unless it is given: OK, which is picked at first, or Yes to a merge, where nothing is. */
async function pass(n: number, no: number) {
  const state = async () => (await api('intents/' + (await intent(n)).id + '/tasks')).items.find((t: TaskRow) => t.no === no)?.state
  await poll('gate i' + n + '#' + no + ' waits', async () => ['waiting', 'answered'].includes(await state()))
  if (await state() === 'answered') return
  await open(n)
  await page.getByRole('tab', { name: 'Flow' }).click()
  await page.getByRole('button', { name: new RegExp('^i' + n + '#' + no + ' ') }).click()
  const panel = page.locator('[data-task-panel]')
  // Of the version it began with, or of the new one.
  const submit = panel.getByRole('button', { name: /^(Submit|Answer)$/ }), yes = panel.getByRole('radio', { name: /^(Yes|OK)/ })
  await submit.waitFor()
  if (await yes.count() > 0) await yes.click()
  await submit.click()
  await panel.locator('[data-answer="confirmed"]').waitFor()
}
async function gates() {
  // What was made, and then its merge.
  for (const n of [1, 2]) for (const no of [2, 3]) await pass(n, no)
  for (const h of ['B', 'C'] as const) waitFile(h, 'merged')
  assert.equal((await merges()).length, 2)
}
async function race() {
  on('B', 'touch case/push')
  await poll('B pushed', async () => (await merges()).some(m => m.intent_no === 1 && m.result))
  on('C', 'touch case/push')
  // Its push is refused. What it made of both is another commit, which the user is asked about again.
  await pass(2, 4)
  await poll('one refusal, two merges', async () => (await merges()).filter(m => m.result).length === 3)
  const done = await merges()
  for (const m of done) log('merge ' + m.id + ' intent ' + m.intent_no + ' ' + m.head_sha + ' ' + JSON.stringify(m.result))
  const git = 'git --git-dir=notes.git'
  assert.equal(on('A', git + ' show main:notes.txt'), 'one\ntwo\nthree')
  assert.equal(done.filter(m => m.intent_no === 2 && m.result && 'failed' in m.result.outcome).length, 1)
  for (const n of [1, 2]) {
    const sha = on('A', git + ' rev-parse main' + (n === 1 ? '^2' : ''))
    assert(done.some(m => m.intent_no === n && m.result && 'merged' in m.result.outcome &&
      m.result.outcome.merged.sha === sha && m.head_sha === sha))
  }
  await openProject()
  await page.getByRole('tab', { name: 'Merges' }).click()
  await page.locator('[data-merges]').waitFor()
}
async function reboot() {
  const manager = (await notes()).manager_agent
  const before = await merges()
  tunnel?.kill()
  await admin('reboot')
  await admin('booted')
  await forward()
  await online()
  await poll('manager resumed', async () => {
    const a = (await notes()).manager_agent
    return a.id === manager.id && a.generation === manager.generation + 1 && a.state === 'idle'
  })
  log('manager start ' + manager.generation + ' -> ' + (manager.generation + 1))
  assert.deepEqual(await merges(), before)
}
async function finish() {
  for (const i of await intents()) {
    await tell(i.no, 'Finish.')
    await poll('manager ended ' + i.title, async () => !(await intent(i.no)))
  }
  await poll('both done', async () => (await notes()).ended === 2 && (await live()).length === 1)
  await openProject()
  await page.getByText(/is done:/).first().waitFor()
  const managerId = (await notes()).manager_agent.id
  for (const m of await machines()) {
    const p = await api('machines/' + m.id + '/processes')
    assert(p.complete && p.items.every((x: {agent: string}) => x.agent === managerId), m.name + ' leftover')
  }
}

function collect() {
  for (const h of hosts) {
    // Filter on the guest. Neither the journal nor an agent's full brief travels.
    const selected = on(h, `systemctl --user show workriver-machine -p ActiveState -p MainPID -p ExecMainStartTimestamp
      if test -e case/claude.log; then
        grep -E '^(close request to worker exit|kept on this machine|\\$ workriver (merge |team finish|task deliver|agent close|intent done)|.*\\[rejected\\]|CONFLICT )' case/claude.log || :
      fi`)
    writeFileSync(join(out, h + '.log'), selected + '\n')
  }
}

type Step = [string, () => Promise<void>]
const steps: Step[] = [
  ['install', install], ['join-B', () => add('B')], ['join-C', () => add('C')], ['mark', mark],
  ...hosts.map((h): Step => ['upgrade-' + h, () => upgrade(h)]),
  ['systemd', systemd], ['reconnect', reconnect], ['teams', teams],
  ['first-push', async () => {
    await ready(1)
    await push(1, 'first')
    await shot('B-first')
    await ready(2)
    await push(2, 'C')
  }],
  ['single', () => push(1, 'single', 'second.txt')],
  ['many', async () => {
    const { repository, id } = await lineOf(1)
    on('A', 'seq 3500 | sed "s|.*|update refs/workriver/lines/load-& refs/workriver/lines/' + id + '|" | git --git-dir=d/mirror/' + repository + '.git update-ref --stdin')
    await push(1, '3500 extra mirror refs', 'third.txt')
  }],
  ['timing', () => timing(1)],
  ['cut-B', () => offline('Link')], ['stop-C', outage], ['deliver-C', () => deliver(2)], ['gates', gates], ['race', race],
  ['stop-data', () => offline('Data')], ['reboot', reboot], ['finish', finish],
]

async function drive() {
  if (first === 'done') return
  const index = steps.findIndex(([name]) => name === first)
  assert(index >= 0, 'unknown step ' + first)
  if (first === 'cut-B') await admin('restore')
  if (first === 'stop-data') on('A', service + ' start workriver-data')
  if (index > 0) await forward()
  save(stepFile, first)
  for (const [i, [name, act]] of steps.entries()) {
    if (i < index) continue
    log('start ' + name)
    await act()
    await shot(name)
    if (name === 'finish') collect()
    log('passed ' + name)
    save(stepFile, steps[i + 1]?.[0] ?? 'done')
  }
}
try {
  await drive()
} catch (e) {
  const message = String(e)
  log('STOP ' + read(stepFile) + ' ' + message)
  await shot('stop-' + read(stepFile)).catch(() => {})
  try { collect() } catch { log('guest logs incomplete') }
  process.exitCode = 1
} finally {
  tunnel?.kill()
  await browser.close()
}
