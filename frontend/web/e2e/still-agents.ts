// The agents of a made-up intent for the rule's test (still.spec.ts): what the page reads of
// them is the test's, everything else the service's. `draw` changes them and returns once the
// page has drawn that answer: a last agent, which no case touches, says which reading it is of.
import { expect, type Page } from '@playwright/test'
import type { Agent, Order } from '../src/next/api/wire'
import { project, signIn, type Daemon } from './daemon'
import { rewrite } from './fixtures'

export type Row = Partial<Agent> & { name: string }

export const order = (kind: Order['kind'], word: Order['word'], more: Partial<Order> = {}): Order => ({ id: `${kind}-${more.turn ?? 0}-${word}`, kind, generation: 1, turn: null, state: 'not_done', reason: null, word, ...more })
export const held = (message: string, agoMs: number, waiting: number): Partial<Agent> => ({ waits: { held: { message, since: new Date(Date.now() - agoMs).toISOString() }, waiting } })
export const waiting = (n: number): Partial<Agent> => ({ waits: { held: null, waiting: n } })
export const working = (turn: number): Partial<Agent> => ({ state: 'working', turn, situation: { row: 'working' } })
export const idle: Partial<Agent> = { state: 'idle', situation: { row: 'idle' } }

export async function agentsScene(page: Page, d: Daemon) {
  const harbor = await project(d, 'harbor')
  const intent = harbor.intent(13)
  const template = (await d.api.get<{ items: Agent[] }>(`/api/agents?project=${harbor.id}&intent=${intent.id}&state=closed`)).items[0]!
  const ids = new Map<string, string>()
  const id = (name: string) => ids.get(name) ?? (ids.set(name, crypto.randomUUID()), ids.get(name)!)
  const made = (r: Row): Agent => (r.id && ids.set(r.name, r.id), {
    ...template, role: 'worker', generation: 1, turn: 1, state_since_ms: Date.UTC(2026, 0, 1), unusable_reason: null, unusable_since_ms: null, start_error: null, closed_generation: null,
    blind: null, start_again: false, orders: [], waits: { held: null, waiting: 0 }, leftovers: 0, ...idle, ...r, id: r.id ?? id(r.name),
  })
  let rows: Agent[] = []
  let reading = 0
  const witness = () => made({ name: 'zz-witness', state: 'stopped', situation: { row: 'stopped' }, start_error: { kind: 'text', text: `reading ${reading}.` } })
  await page.route('**/api/agents?*', r =>
    rewrite(r, body => {
      const q = new URL(r.request().url()).searchParams
      const mine = new Set(rows.map(a => a.id))
      const live = q.get('state') === 'live'
      if (live) body.items = [...rows.filter(a => a.state !== 'closed'), witness()]
      else body.items = [...body.items.filter((a: Agent) => !mine.has(a.id)), ...rows.filter(a => a.state === 'closed')]
    }),
  )
  await signIn(page, d)
  const line = (name: string) => page.locator(`li[data-agent="${id(name)}"]`)
  const shows = () => expect(line('zz-witness').locator('[data-says]')).toContainText(`reading ${reading}.`)
  const posts: { url: string; body: unknown }[] = []
  page.on('request', r => void (r.method() === 'POST' && !r.url().endsWith('/changes') && posts.push({ url: new URL(r.url()).pathname, body: r.postDataJSON() })))
  return {
    line,
    id,
    /** The real agent whose record the made-up ones are copied from: it has an output to open. */
    real: template.id,
    machine: template.machine,
    posts,
    list: page.locator('[data-agents] > section').first(),
    act: (name: string, act: string) => line(name).locator(`[data-act="${act}"]`),
    async open(first: Row[], toWork: (page: Page) => Promise<void> = async () => {}, query = '') {
      rows = first.map(made)
      await page.goto(`${d.origin}/p/${harbor.id}/i/${intent.id}?view=agents${query}`)
      await toWork(page)
      await shows()
    },
    async draw(next: Row[]) {
      rows = next.map(made)
      reading++
      // Any edit of the intent makes the page read its agents again.
      expect((await d.api.post(`/api/intents/${intent.id}/edit`, { goal: `goal ${reading}` })).status).toBe(200)
      await shows()
    },
  }
}
