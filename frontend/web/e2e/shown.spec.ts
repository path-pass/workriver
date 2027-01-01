// What the page shows, in 17 states of made-up data, written to a directory: for a builder who
// changes how it looks and has to prove that nothing was lost by accident. Skipped unless
// `WORKRIVER_SHOWN=DIR` is set. Run it on the merge base (`WORKRIVER_NEXT=<its binary>`) and on
// the branch, each into a directory of its own, and compare the two: a line that is gone is a
// thing that can no longer be read or pressed. It does not see what stands only in a tip that
// opens on a press or on focus (`ui/Tip.tsx`).
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import type { TaskRow } from '../src/next/api/wire'
import { codeLine, copied, makeRepository } from './code'
import { project, signIn, type Daemon } from './daemon'
import { expect, fixedAgents, settled, test } from './fixtures'

const DIR = process.env.WORKRIVER_SHOWN
interface Message { id: string; kind: string; record: { kind: string } | null }

/** The 17 states, each by its name and its address. */
async function states(d: Daemon): Promise<[string, string][]> {
  const c = codeLine(d.data)
  const p = await project(d, 'harbor')
  const items = async <T>(path: string) => (await d.api.get<{ items: T[] }>(path)).items
  const under = await Promise.all(p.intents.filter(i => i.state === 'delegated').map(async i => ({ id: i.id, tasks: await items<TaskRow>(`/api/intents/${i.id}/tasks`), said: (await d.api.get<{ messages: Message[] }>(`/api/chat?place=intent:${i.id}&limit=200`)).messages })))
  const of = (is: (t: TaskRow) => boolean) => under.flatMap(i => i.tasks.filter(is).map(t => `/p/${p.id}/i/${i.id}?view=flow&task=${t.id}`))[0]!
  const at = (query: string, is: (m: Message) => boolean) => under.flatMap(i => i.said.filter(is).map(m => `/p/${p.id}/i/${i.id}?view=agents${query}${m.id}`))[0]!
  const loose = (await d.api.get<{ commits: { hash: string }[] }>(`/api/lines/${c.line}/diff?patches=no`)).commits[0]!
  const ended = (await items<{ id: string; no: number }>(`/api/projects/${p.id}/intents?state=ended`)).find(i => i.no === 1)!
  const here = `/p/${c.project}/i/${c.intent}`
  return [
    ['home', '/'], ['needs you', `/p/${p.id}?right=needs`], ['machines', '/machines'],
    ['merges', `/p/${p.id}?view=merges`], ['to-dos', `/p/${p.id}?view=todos`], ['manager', `/p/${p.id}?view=manager`],
    ['flow', `${here}?view=flow`], ['code', `${here}?view=code`], ['agents', `${here}?view=agents`],
    ['a commit of no task', `${here}?view=flow&commit=${loose.hash}`],
    ['a task handed in', of(t => t.kind === 'implement' && t.state === 'delivered')],
    ['a review handed in', of(t => t.kind === 'review' && t.state === 'delivered')],
    ['a gate that waits', of(t => t.kind === 'gate' && t.state === 'waiting')],
    ['a thread', at('&thread=', m => m.kind === 'text')],
    ['a request', at('#m-', m => m.record?.kind === 'approval')],
    ['a draft', `/p/${p.id}/i/${p.intents.find(i => i.state === 'draft')!.id}`],
    ['a long channel', `/p/${p.id}/i/${ended.id}`],
  ]
}

/** What can be read and pressed, and each word shown on hover, without what is of this run: its folder, times, and how the machine fares. */
async function shown(page: Page, d: Daemon) {
  const hover = await page.locator('[title]').evaluateAll(all => all.filter(e => e.checkVisibility()).map(e => `${e.tagName.toLowerCase()}: ${e.getAttribute('title')}`))
  return `${await page.locator('body').ariaSnapshot()}\n\nOn hover\n${hover.join('\n')}\n`
    .replaceAll(d.dir, '…')
    .replace(/(?<=· read )\w+ \d+, \d+/g, '…')
    .replace(/\d+:\d\d(:\d\d)?( [AP]M)?|[\d.]+ (%|GB|min|h|(minutes?|hours?|days?) ago)(?=\W)/g, '…')
}

test.describe('what the page shows', () => {
  test.skip(!DIR, 'WORKRIVER_SHOWN names no directory')
  test.use({ seeded: { profile: 'small', options: { edit: fixedAgents, before: makeRepository } }, viewport: { width: 1440, height: 1600 } })
  test('is written down, state by state', async ({ page, d }) => {
    test.setTimeout(240_000)
    await copied(d, codeLine(d.data))
    mkdirSync(DIR!, { recursive: true })
    await signIn(page, d)
    const origin = new URL(page.url()).origin
    for (const [name, path] of await states(d)) {
      await page.goto(origin + path)
      await settled(page)
      await expect(page.locator('div[data-placeholder]')).toHaveCount(0)
      writeFileSync(join(DIR!, `${name}.txt`), await shown(page, d))
    }
  })
})
