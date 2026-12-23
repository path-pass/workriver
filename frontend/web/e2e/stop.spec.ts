// The measurements' daemon on a directory they share (PERF_DATA, perf/measure.ts): a run owns
// what it started, and holds it: the directory from before its daemon starts until its stop has
// ended every host there; its stop acts once; its daemon serves by its own word, not by whoever
// answers on its port. A start while another run holds the directory touches nothing of it.
import { execFileSync } from 'node:child_process'
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { join } from 'node:path'
import { target } from '../perf/measure'
import { BINARY, TEMP, held, hold, locks, served } from './daemon'
import { attachLog, expect, test } from './fixtures'

test('two daemons keep both logs when the fixture stops last', async ({}, info) => {
  mkdirSync(TEMP, { recursive: true })
  const logs = ['second daemon: machine exited before binding', 'fixture daemon']
  for (const text of logs) {
    const dir = mkdtempSync(join(TEMP, 'd-'))
    try {
      writeFileSync(join(dir, 'serve.log'), text)
      await attachLog(dir, true)
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  }
  const files = info.attachments.filter(a => a.name === 'serve.log')
  expect(files.map(a => readFileSync(a.path!, 'utf8'))).toEqual(logs)
})

for (const when of ['before binding', 'after binding']) {
  test(`a machine exiting ${when} leaves its public output`, async ({}, info) => {
    mkdirSync(TEMP, { recursive: true })
    const dir = mkdtempSync(join(TEMP, 'log-'))
    const binary = join(dir, 'service')
    const log = openSync(join(dir, 'serve.log'), 'a')
    try {
      writeFileSync(join(dir, 'workriver.json'), '{"machine_id":"fixture"}')
      // The page waits for its owner to stop it. Its two lines arrive together.
      writeFileSync(binary, `#!/usr/bin/perl
if ($ARGV[0] eq 'serve') {
  $| = 1;
  print "serving $ARGV[2] on 127.0.0.1:0\\n${when === 'after binding' ? 'bound fixture\\n' : ''}";
  select undef, undef, undef, undef;
}
print "machine stdout\\n";
print STDERR "machine stderr\\nAuthorization: private\\n";
exit 1;
`, { mode: 0o700 })
      const start = served(binary, dir, 0, process.env, log, 30_000, undefined, failed => attachLog(dir, failed))
      if (when === 'before binding') {
        await expect(start).rejects.toThrow('machine exited before binding (1)')
      } else {
        const run = await start
        try {
          await expect(run.exited).rejects.toThrow('machine exited (1)')
        } finally {
          await run.stop()
        }
      }
      const file = info.attachments.find(a => a.name === 'serve.log')
      expect(file).toBeDefined()
      const text = readFileSync(file!.path!, 'utf8')
      expect(text.includes('machine stdout') && text.includes('machine stderr') && text.includes('serving <dir>')).toBe(true)
      expect(text.includes('[redacted]') && !text.includes('private')).toBe(true)
    } finally {
      closeSync(log)
      rmSync(dir, { recursive: true, force: true })
    }
  })
}

/** A seeded `small` in a directory of its own, served in place as PERF_DATA is. */
function shared(): { dir: string; data: string } {
  mkdirSync(TEMP, { recursive: true })
  const dir = mkdtempSync(join(TEMP, 'perf-'))
  const home = join(dir, 'home')
  mkdirSync(home, { mode: 0o700 })
  const env: NodeJS.ProcessEnv = { ...process.env, HOME: home }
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
        const now = locks(data).filter(l => held(l))
        const same = now.length > 0 && now.join() === up.join()
        up = now
        return same
      },
      { intervals: [1000] },
    )
    .toBe(true)
  const end = Date.now() + 2000
  while (Date.now() < end) {
    expect(up.filter(l => !held(l)), 'locks let go').toEqual([])
    await new Promise(r => setTimeout(r, 100))
  }
  return up
}

test('a refused opening reports the reason and releases both locks', async () => {
  const { dir, data } = shared()
  try {
    execFileSync('sqlite3', [join(data, 'workriver.sqlite'), 'UPDATE machine SET command_table=id'])
    await expect(target(data)).rejects.toThrow(/refused .+: projects\.other_table/)
    expect(held(join(data, 'serve.lock'))).toBe(false)
    expect(held(join(data, 'lock'))).toBe(false)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('a refused machine start reaps the page and releases the outer lock', async () => {
  const { dir, data } = shared()
  const pin = await hold(join(data, 'lock'))
  let credited: Awaited<ReturnType<typeof target>> | undefined
  try {
    credited = await target(data).catch(() => undefined)
    expect(credited).toBeUndefined()
    expect(held(join(data, 'serve.lock'))).toBe(false)
    expect(held(data + '.lock')).toBe(false)
    expect(held(join(data, 'lock'))).toBe(true)
    expect(existsSync(join(data, 'end'))).toBe(false)
  } finally {
    await credited?.stop()
    await pin.release()
    rmSync(dir, { recursive: true, force: true })
  }
})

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
    await expect(target(data)).rejects.toThrow('is held by another run')
    expect(existsSync(join(data, 'end')), 'no end file').toBe(false)
    expect(await live(data)).toEqual(up)
  } finally {
    await run.stop()
  }
  rmSync(dir, { recursive: true, force: true })
})

test('a_start_while_another_run_ends_its_agents_there_does_not_serve', async () => {
  test.setTimeout(120_000)
  const { dir, data } = shared()
  const first = await target(data)
  const up = await live(data)
  // The lock of an agent with no host, held here: the first run's stop drains (its end file
  // written) until it is let go.
  const pin = await hold(locks(data).find(l => !up.includes(l))!)
  const stopping = first.stop()
  let second: Awaited<ReturnType<typeof target>> | undefined
  try {
    await expect.poll(() => existsSync(join(data, 'end'))).toBe(true)
    expect(held(join(data, 'lock')), "the first run's daemon has ended").toBe(false)
    second = await target(data).catch(() => undefined)
    expect(second, 'a start while the first run drains').toBeUndefined()
  } finally {
    await pin.release()
    await stopping
    await second?.stop()
  }
  expect(existsSync(join(data, 'end'))).toBe(false)
  rmSync(dir, { recursive: true, force: true })
})

test('a_stop_called_again_ends_nothing_of_the_next_run', async () => {
  test.setTimeout(120_000)
  const { dir, data } = shared()
  const first = await target(data)
  await live(data)
  await first.stop()
  const second = await target(data)
  try {
    const up = await live(data)
    await first.stop()
    expect(existsSync(join(data, 'end')), 'no end file').toBe(false)
    expect(await live(data)).toEqual(up)
  } finally {
    await second.stop()
  }
  rmSync(dir, { recursive: true, force: true })
})

test('a_daemon_that_fails_is_not_taken_for_another_listener_on_its_port', async () => {
  test.setTimeout(120_000)
  const { dir, data } = shared()
  // Another listener answering 401 on the port the daemon is given: the daemon cannot bind it.
  const other = createServer((_, res) => {
    res.statusCode = 401
    res.end()
  })
  await new Promise<void>(ok => other.listen(0, '127.0.0.1', ok))
  const port = (other.address() as AddressInfo).port
  let credited: Awaited<ReturnType<typeof target>> | undefined
  try {
    credited = await target(data, port).catch(() => undefined)
    expect(credited, 'a daemon that did not serve').toBeUndefined()
  } finally {
    other.closeAllConnections()
    await new Promise(ok => other.close(ok))
  }
  expect(existsSync(join(data, 'end')), 'no end file').toBe(false)
  // Nothing of the directory is kept: a start serves it.
  const run = await target(data)
  await live(data)
  await run.stop()
  rmSync(dir, { recursive: true, force: true })
})
