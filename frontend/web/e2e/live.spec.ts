// The page kept live (page.md 21.2 items 2 and 4): one stream; on every (re)connection every
// open view reads again; offline, what is shown stays and a bar says so.
import { attachInputs } from './inputState'
import { forward, project, type Forward } from './daemon'
import { enter, expect, fixedTest, row, settled, test } from './fixtures'

let net: Forward
test.beforeEach(async ({ d }) => {
  net = await forward(d)
})
test.afterEach(async ({}, info) => {
  try {
    await attachInputs(info)
  } finally {
    await net.close()
  }
})


test('a_change_while_disconnected_is_read_after_the_reconnection', async ({ page, d }) => {
  await enter(page, d, 'harbor', net)
  await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
  // Silence first (the daemon's start settles), so that nothing but the reconnection can
  // make the page read: one commit while no connection is open, then silence.
  await settled(page)
  net.cut()
  await expect(page.locator('[data-connection="lost"]')).toBeVisible()
  // A change made while the page has no stream: no notice reaches it.
  const harbor = await project(d, 'harbor')
  const w = await d.api.post(`/api/projects/${harbor.id}/intents`, { title: 'Made while away', goal: 'A change the page has not heard of.' })
  expect(w.status).toBe(200)
  await page.waitForTimeout(1500)
  await expect(page.locator('[data-level="two"]')).not.toContainText('Made while away')
  net.restore()
  // The stream's first event: every open view reads again.
  await expect(page.locator('[data-level="two"]')).toContainText('Made while away')
  await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
})

test('a_lost_connection_keeps_what_is_shown_and_reads_again_when_back', async ({ page, d }) => {
  await enter(page, d, 'harbor', net)
  await expect(row(page, 'i13')).toBeVisible()
  await settled(page)
  let reads = 0
  page.on('request', r => /\/api\/projects\/[^/]+\/sidebar/.test(r.url()) && reads++)
  net.cut()
  await expect(page.locator('[data-connection="lost"]')).toBeVisible()
  // What was shown stays: no empty list, no failure in its place.
  await expect(row(page, 'i13')).toBeVisible()
  await expect(page.locator('[data-failed]')).toHaveCount(0)
  const before = reads
  net.restore()
  await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
  await expect.poll(() => reads).toBeGreaterThan(before)
  await expect(row(page, 'i13')).toBeVisible()
})

fixedTest('the stream is one request while nothing changes', async ({ page, d }) => {
  const api: string[] = []
  page.on('request', r => new URL(r.url()).pathname.startsWith('/api/') && api.push(new URL(r.url()).pathname))
  await enter(page, d, 'harbor')
  await settled(page)
  const quiet = api.length
  await page.waitForTimeout(5000)
  expect(api.slice(quiet)).toEqual([])
  expect(api.filter(p => p === '/api/changes')).toHaveLength(1)
})
