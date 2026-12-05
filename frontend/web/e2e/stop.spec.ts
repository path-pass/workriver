// The measurements' daemon on a directory they share (PERF_DATA, perf/measure.ts): its stop acts
// only on a directory whose daemon this run started and saw serve, and leaves nothing behind
// that ends the next run's agents; a start refused there touches nothing of the run that holds it.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { target } from '../perf/measure'
import { BINARY, TEMP, held, locks } from './daemon'
import { expect, test } from './fixtures'

/** A seeded `small` in a directory of its own, served in place as PERF_DATA is. */
function shared(): { dir: string; data: string } {
  mkdirSync(TEMP, { recursive: true })
  const dir = mkdtempSync(join(TEMP, 'perf-'))
  const home = join(dir, 'home')
  mkdirSync(home, { mode: 0o700 })
  const env: NodeJS.ProcessEnv = { ...process.env, HOME: home, WORKRIVER_USER: '1' }
  delete env.WORKRIVER_TOKEN
  const data = join(dir, 'data')
  execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'], { env, stdio: 'ignore' })
  return { dir, data }
}

/**
 * The locks of `data`'s agents that have a host (an ended agent has none): held, the same ones
 * a second apart, and still all held 2 s later.
 */
async function live(data: string): Promise<string[]> {
  let up: string[] = []
  await expect
    .poll(
      () => {
        const now = locks(data).filter(held)
        const same = now.length > 0 && now.join() === up.join()
        up = now
        return same
      },
      { timeout: 30_000, intervals: [1000] },
    )
    .toBe(true)
  const end = Date.now() + 2000
  while (Date.now() < end) {
    expect(up.filter(l => !held(l)), 'locks let go').toEqual([])
    await new Promise(r => setTimeout(r, 100))
  }
  return up
}

test('a_directory_served_twice_in_a_row_has_its_agents_both_times', async () => {
  test.setTimeout(120_000)
  const { dir, data } = shared()
  let run: Awaited<ReturnType<typeof target>> | undefined = await target(data)
  try {
    const first = await live(data)
    await run.stop()
    run = undefined
    expect(existsSync(join(data, 'end')), 'the end file is gone with the stop').toBe(false)
    run = await target(data)
    expect(await live(data)).toEqual(first)
  } finally {
    await run?.stop()
  }
  rmSync(dir, { recursive: true, force: true })
})

test('a_start_refused_on_a_directory_served_now_ends_nothing_of_it', async () => {
  test.setTimeout(120_000)
  const { dir, data } = shared()
  const run = await target(data)
  try {
    const up = await live(data)
    await expect(target(data)).rejects.toThrow('the daemon did not serve')
    expect(existsSync(join(data, 'end')), 'no end file').toBe(false)
    expect(await live(data)).toEqual(up)
  } finally {
    await run.stop()
  }
  rmSync(dir, { recursive: true, force: true })
})
