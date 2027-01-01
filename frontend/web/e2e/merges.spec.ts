// A project's merges (page.md 6.1, R9): the requests the service answers, drawn whole, grouped
// by intent in the service's order, the open ones first within an intent; each with its
// result in words, its implementation and reviews by their names.
import { expect, test } from './fixtures'
import { signIn, type Daemon } from './daemon'

interface Request {
  id: string
  intent: string
  head_sha: string
  state: 'requested' | 'withdrawn'
  result: { outcome: { merged: { sha: string; how: string } } | { failed: { note: string | null } } } | null
  shows: { implementations: { task: string; no: number }[] }
}

/** The project with the most merge requests, and its requests as the service answers them. */
async function busiest(d: Daemon) {
  const ps = await d.api.get<{ items: { id: string }[] }>('/api/projects')
  let best: { id: string; items: Request[] } | undefined
  for (const p of ps.items) {
    const items = (await d.api.get<{ items: Request[] }>(`/api/projects/${p.id}/merges`)).items
    if (!best || items.length > best.items.length) best = { id: p.id, items }
  }
  return best!
}

test("the merges: the service's order, grouped by intent, open first; each result in words", async ({ page, d }) => {
  const p = await busiest(d)
  expect(p.items.length, 'the seed has merge requests').toBeGreaterThan(0)
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${p.id}?view=merges`)
  await expect(page.locator('[data-merges]')).toBeVisible()
  // The groups in the order their intents first come in the service's list.
  const intents = [...new Set(p.items.map(r => r.intent))]
  await expect(page.locator('[data-merge-group]')).toHaveCount(intents.length)
  await expect.poll(() => page.locator('[data-merge-group]').evaluateAll(gs => gs.map(g => g.getAttribute('data-merge-group')))).toEqual(intents)
  // Within each, every request of it, its open ones first, else as listed.
  const open = (r: Request) => r.result === null && r.state !== 'withdrawn'
  for (const i of intents) {
    const mine = p.items.filter(r => r.intent === i)
    const want = [...mine.filter(open), ...mine.filter(r => !open(r))].map(r => r.id)
    await expect.poll(() => page.locator(`[data-merge-group="${i}"] [data-merge]`).evaluateAll(ls => ls.map(l => l.getAttribute('data-merge')))).toEqual(want)
  }
  // A merged one says its commit and how; its implementation is named i<no>#<n>.
  const merged = p.items.find(r => r.result !== null && 'merged' in r.result.outcome)!
  const m = (merged.result!.outcome as { merged: { sha: string; how: string } }).merged
  const row = page.locator(`[data-merge="${merged.id}"]`)
  await expect(row.locator('[data-outcome]')).toHaveText(`merged ${m.sha.slice(0, 8)} (${m.how === 'fast_forward' ? 'fast-forward' : m.how === 'merge_commit' ? 'merge commit' : 'other'})`)
  for (const x of merged.shows.implementations) await expect(row.locator(`[data-ran="${x.task}"]`)).toContainText(new RegExp(`^i\\d+#${x.no}`))
  // A name opens the intent with that task.
  const first = merged.shows.implementations[0]
  if (first) {
    await row.locator(`[data-ran="${first.task}"] button`).click()
    await expect(page).toHaveURL(new RegExp(`/i/${merged.intent}.*task=${first.task}`))
  }
})
