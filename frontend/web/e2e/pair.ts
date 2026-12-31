// The data service, the always-on machine and a second machine, each in a directory of its
// own, and one operation followed through them (perf/twoTrace.ts).
import { execFileSync } from 'node:child_process'
import { existsSync, rmSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { randomUUID } from 'node:crypto'
import { expect, type Page } from '@playwright/test'
import type { Agent, IntentLine, Machines } from '../src/next/api/wire'
import { marks, recorded, service, type Evidence, type Mark, type Stretch } from '../perf/twoTrace'
import { signIn, type Daemon } from './daemon'
import type { Second } from './second'

export const SECOND = '0c9d1f5e-3b7a-4c11-9a52-6e0f7b1d2a34'

/** The second machine on record with the first one's harnesses, never connected. */
export const registered = `
  insert into machine(id,created_at,updated_at,name,state) select '${SECOND}',created_at,updated_at,'mini','active' from machine where local=1;
  insert into machine_harness(machine_id,harness,created_at,updated_at,path,version,models,seen_at)
    select '${SECOND}',harness,created_at,updated_at,path,version,models,seen_at from machine_harness where machine_id=(select id from machine where local=1);`

export interface Lead { id: string; intent: string; project: string; machine: string }

/** A project whose manager runs on the always-on machine, and a teamlead idle on each machine asked for. */
export async function teams(d: Daemon, on: string[]): Promise<Lead[]> {
  const model = { harness: 'codex' }
  const made = await d.api.post('/api/projects', { title: 'search', manager: model, lead: model })
  expect(made.status, JSON.stringify(made.body)).toBe(200)
  const project: string = made.body.project.id
  const leads: Lead[] = []
  for (const machine of on) {
    const r = await d.api.post<{ intent: IntentLine }>(`/api/projects/${project}/intents`, { title: 'fix search', goal: 'search finds it again' })
    const intent = r.body.intent.id
    expect((await d.api.post(`/api/intents/${intent}/delegate`, { machine })).status).toBe(200)
    let lead: Agent | undefined
    await expect.poll(async () => {
      lead = (await d.api.get<{ items: Agent[] }>(`/api/agents?project=${project}&intent=${intent}&state=live`)).items[0]
      return lead?.state
    }, { timeout: 125_000 }).toBe('idle')
    leads.push({ id: lead!.id, intent, project, machine })
  }
  return leads
}

export const local = async (d: Daemon) => (await d.api.get<Machines>('/api/machines')).this

/** Two pages of one session: where the user writes to `lead`, and where its output is drawn. */
export async function views(page: Page, d: Daemon, lead: Lead) {
  await signIn(page, d)
  const at = `${d.origin}/p/${lead.project}/i/${lead.intent}`
  await page.goto(at)
  await expect(page.locator('[data-box]')).toBeEditable()
  const output = await page.context().newPage()
  await output.goto(`${at}?view=agents&agent=${lead.id}`)
  await expect(output.locator('[data-output-list]')).toBeVisible()
  return { write: page, output }
}

/** When the element that says `word` can first be seen, on the page's clock, and which it is:
 *  a message is drawn as a draft first, and named once the service has numbered it. */
export const shown = (page: Page, selector: string, id: 'message' | 'seq', word: string) =>
  page.evaluate(({ selector, id, word }) => new Promise<{ at: number; id: string }>(ok => {
    let first: number | undefined
    const look = () => {
      for (const e of document.querySelectorAll<HTMLElement>(selector)) {
        if (!e.textContent?.includes(word)) continue
        const r = e.getBoundingClientRect(), value = e.dataset[id]
        if (!value || !e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))) continue
        first ??= Date.now()
        if (!value.startsWith('draft:')) return ok({ at: first, id: value })
      }
      requestAnimationFrame(look)
    }
    look()
  }), { selector, id, word })

export const until = async (data: string, what: string, found: (m: Mark) => boolean) => {
  await expect.poll(() => marks(data).some(found), { message: what, intervals: [20] }).toBe(true)
}

/** A known stretch of time in which the rig itself holds the operation. */
export type Held = { from: number; to: number }
const HELD_MS = 700
async function pause(): Promise<Held> {
  const from = Date.now()
  await new Promise(ok => setTimeout(ok, HELD_MS))
  return { from, to: Date.now() }
}

/** The user sends one word to `lead` from the page; its answer is drawn. `hold`: one stretch held. */
export async function operate(d: Daemon, second: Second, lead: Lead, view: { write: Page; output: Page }, hold?: Stretch): Promise<{ evidence: Evidence; held?: Held }> {
  const word = 'trace' + randomUUID().replaceAll('-', '')
  const own = shown(view.write, '[data-conversation-list] [data-message]', 'message', word)
  const drawn = shown(view.output, '[data-output-list] [data-block="text"]', 'seq', word)
  const at = lead.machine === second.id ? second.data : d.machineAt
  const box = view.write.locator('[data-box]')
  await box.fill(word)
  const enter = view.write.evaluate(() => new Promise<number>(ok => {
    document.querySelector('[data-box]')!.addEventListener('keydown', () => ok(Date.now()), { capture: true, once: true })
  }))
  const written = () => until(d.data, 'the message is written', m => m[1] === 'message' && m[2] === message)
  const saidThere = () => until(at, 'the word is said', m => m[1] === 'source' && m[4] === word)
  const copied = () => until(d.data, 'the word is stored', m => m[1] === 'copy' && m[2] === lead.id && Number(m[3]) >= service(at, lead.id, word).said!.seq)
  let message = ''
  let held: Promise<Held> | undefined
  // Of this request alone: the one that carries the word.
  const answer = view.write.waitForResponse(r => new URL(r.url()).pathname === '/api/chat/post' && !!r.request().postData()?.includes(word))
  const fifo = join(at, 'measure', lead.id)
  const reads = `**/api/agents/${lead.id}/output**`
  let release!: () => void
  const released = new Promise<void>(ok => (release = ok))

  if (hold === 'written') await view.write.route('**/api/chat/post', async r => { held = pause(); await held; await r.continue() })
  if (hold === 'said') {
    expect(lead.machine, 'only the second machine is stopped here').toBe(second.id)
    second.child!.kill('SIGSTOP')
  }
  if (hold === 'stored') { rmSync(join(at, 'measure', 'held'), { force: true }); execFileSync('mkfifo', [fifo]) }
  if (hold === 'drawn') await view.output.route(reads, async r => { await released; await r.continue() })
  await box.press('ControlOrMeta+Enter')
  message = (await (await answer).json()).message.id
  await written()
  if (hold === 'said') { held = pause(); await held; second.child!.kill('SIGCONT') }
  await saidThere()
  if (hold === 'stored') {
    await expect.poll(() => existsSync(join(at, 'measure', 'held'))).toBe(true)
    held = pause()
    await held
    await writeFile(fifo, 'go')
    rmSync(fifo) // `held` stays: no later send stops.
  }
  await copied()
  if (hold === 'drawn') { held = pause(); await held; release() }
  const [o, s] = await Promise.all([own, drawn])
  await view.write.unrouteAll({ behavior: 'wait' })
  await view.output.unrouteAll({ behavior: 'wait' })
  await settled(d, at, lead)
  return {
    evidence: {
      word, agent: lead.id, claimed: lead.machine,
      ...recorded(d.data, lead.id, word),
      page: { enter: await enter, own: o.at, answered: message, message: o.id, drawn: s.at, row: Number(s.id) },
      services: [d.machineAt, second.data].map(dir => service(dir, lead.id, word)),
    },
    ...(held ? { held: await held } : {}),
  }
}

/** Idle, and its last row stored: nothing of the operation is still on its way. */
async function settled(d: Daemon, at: string, lead: Lead) {
  await expect.poll(async () => (await d.api.get<{ agent: Agent }>(`/api/agents/${lead.id}`)).agent.state).toBe('idle')
  const last = service(at, lead.id, '').last[lead.id]!
  await until(d.data, 'the last row is stored', m => m[1] === 'copy' && m[2] === lead.id && Number(m[3]) >= last)
}
