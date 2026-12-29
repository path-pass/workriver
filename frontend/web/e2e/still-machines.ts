// The machines for the rule's test (still.spec.ts): what the page reads of them is the test's.
// `draw` changes them and returns once the page has drawn that answer: a last machine, which no
// case touches, says which reading it is of.
import { expect, type Page } from '@playwright/test'
import type { Harness, Listed, Machine, MachineProcesses, MachineRefusal } from '../src/next/api/wire'
import { project, signIn, type Daemon } from './daemon'
import { rewrite } from './fixtures'

export type Card = Partial<Machine> & { name: string }

export const harness = (name: string, more: Partial<Harness> = {}): Harness => ({
  harness: name, path: `/opt/${name}`, version: '1.0', models: null, seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null, checked_at_ms: null, quota_seen_at_ms: null, ...more,
})
export const refusal = (at_ms: number, message: string): MachineRefusal => ({ at_ms, reason: { kind: 'invalid', code: 'made.up', params: {}, message } })
const OPEN = 'far'
export const process = (pid: number, more: Partial<Listed> = {}): Omit<Listed, 'machine'> => ({ pid, start: 1_700_000_000_000_000, boot: 'b', found: { marker: 'a1:1' }, agent: 'a1', sidecar: false, fence: 1, command: `cmd ${pid}`, listed: 'generation', ...more })

const GiB = 1024 ** 3
const CUT = { status: 422, json: { kind: 'invalid', code: 'machine.cut_off', params: { machine: OPEN }, message: 'cut' } }

export async function machinesScene(page: Page, d: Daemon) {
  const harbor = await project(d, 'harbor')
  const ids = new Map<string, string>()
  const id = (name: string) => ids.get(name) ?? (ids.set(name, crypto.randomUUID()), ids.get(name)!)
  const made = (c: Card): Machine => ({ id: id(c.name), version: '1.2', connected: true, ever_connected: true, heard_at_ms: null, state: 'active', sign_in: [], harnesses: [harness('claude'), harness('codex')], ...c })
  let cards: Machine[] = []
  let list: Omit<Listed, 'machine'>[] | 'cut' = []
  let disks = 1
  let tail: Partial<MachineProcesses> = {}
  let reading = 0
  let gate: Promise<void> | null = null
  await page.route('**/api/machines', r =>
    r.request().method() === 'GET'
      ? rewrite(r, body => void (body.package = { dir: '/srv/workriver', version: '1.2' }, body.items = [...body.items.filter((m: Machine) => m.id === body.this), ...cards, made({ name: `zz-witness ${reading}.`, id: id('zz-witness') })]))
      : r.fallback(),
  )
  await page.route(`**/api/machines/${id(OPEN)}/processes`, async r => {
    const answer = list
    const under = tail
    await gate
    if (answer === 'cut') return r.fulfill(CUT)
    return r.fulfill({ json: { items: answer.map(p => ({ ...p, machine: id(OPEN) })), complete: true, files: [], total: 0, names: { a1: 'worker-1', a2: 'worker-2' }, ...under } })
  })
  await page.route(`**/api/machines/${id(OPEN)}/load`, r =>
    list === 'cut'
      ? r.fulfill(CUT)
      : r.fulfill({ json: { step_seconds: 5, error: disks > 1 ? 'a disk could not be read' : null, samples: [{ at: 1, cpu: 3, mem_used: GiB, mem_total: 2 * GiB, swap_used: 0, swap_total: disks > 1 ? GiB : 0, disks: Array.from({ length: disks }, (_, i) => ({ path: `/volumes/disk-${i}`, free: GiB, total: 2 * GiB })) }] } }),
  )
  await signIn(page, d)
  const card = (name: string) => page.locator(`[data-machine-card="${id(name)}"]`)
  const shows = () => expect(card('zz-witness')).toContainText(`zz-witness ${reading}.`)
  const posts: { url: string; body: unknown }[] = []
  page.on('request', r => void (r.method() === 'POST' && !r.url().endsWith('/changes') && posts.push({ url: new URL(r.url()).pathname, body: r.postDataJSON() })))
  return {
    card,
    id,
    far: card(OPEN),
    posts,
    all: page.locator('[data-machines]'),
    /** What that machine answers from now on. `under`: what is said under its processes. */
    answers(next: Omit<Listed, 'machine'>[] | 'cut', withDisks = 1, under: Partial<MachineProcesses> = {}) {
      list = next
      disks = withDisks
      tail = under
    },
    /** Holds the process answers back until the given function is called. */
    holds() {
      let release!: () => void
      gate = new Promise(ok => (release = () => ok()))
      return release
    },
    async open(first: Card[], toWork: (page: Page) => Promise<void> = async () => {}) {
      cards = first.map(made)
      await page.goto(`${d.origin}/machines/${id(OPEN)}`)
      await toWork(page)
      await shows()
    },
    async draw(next: Card[]) {
      cards = next.map(made)
      reading++
      // A project's edit is told as a change of `projects`, for which the page reads its machines again.
      expect((await d.api.post(`/api/projects/${harbor.id}/edit`, { title: `harbor ${reading}` })).status).toBe(200)
      await shows()
    },
  }
}
