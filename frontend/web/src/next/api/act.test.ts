/// <reference types="node" />
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { OneAtATime } from './act'

const tick = () => new Promise(r => setTimeout(r, 0))

describe('every action is one at a time and shows its refusal in place', () => {
  it('a second run while one is on its way sends nothing', async () => {
    const seen: string[] = []
    const one = new OneAtATime(() => seen.push('changed'))
    let release!: () => void
    let calls = 0
    const f = () => {
      calls += 1
      return new Promise<string>(ok => (release = () => ok('done')))
    }
    const first = one.run(f)
    const second = one.run(f)
    expect(calls).toBe(1)
    expect(one.busy).toBe(true)
    expect(await second).toBeNull()
    release()
    expect(await first).toEqual({ value: 'done' })
    expect(one.busy).toBe(false)
    expect(one.error).toBeNull()
  })

  it('a refusal is kept to show in place, and the next run clears it', async () => {
    const one = new OneAtATime(() => {})
    const refusal = new Error('fixture refusal')
    expect(await one.run(() => Promise.reject(refusal))).toBeNull()
    expect(one.error).toBe(refusal)
    expect(one.busy).toBe(false)
    let release!: () => void
    const next = one.run(() => new Promise<void>(ok => (release = ok)))
    await tick()
    expect(one.error).toBeNull()
    release()
    await next
  })

  it('every write of the page goes through the one runner', () => {
    // The writes are calls.ts's POSTs; every use of one in a component is inside a run of the
    // runner (`.run(`, or an ActDialog's `onSubmit`, which runs it).
    const calls = readFileSync('src/next/api/calls.ts', 'utf8')
    const writes = calls
      .split(/\n(?=export )/)
      .filter(b => /http\(\)\.(post|signOut)\b/.test(b))
      .map(b => /^export const (\w+) =/.exec(b)?.[1])
      .filter((w): w is string => !!w)
    // W1 to W6 (W3 three calls) and W8 to W17, and sign out.
    expect(writes).toHaveLength(19)
    const files: string[] = []
    const walk = (dir: string) => {
      for (const f of readdirSync(dir)) {
        const p = join(dir, f)
        if (statSync(p).isDirectory()) walk(p)
        else if (/\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f) && !p.endsWith('calls.ts')) files.push(p)
      }
    }
    walk('src/next')
    const outside: string[] = []
    for (const file of files) {
      const text = readFileSync(file, 'utf8')
      for (const w of writes) {
        for (const m of text.matchAll(new RegExp(`calls\\.${w}\\(`, 'g'))) {
          const before = text.slice(Math.max(0, m.index! - 240), m.index!)
          if (!/\.run\(|onSubmit=\{?/.test(before)) outside.push(`${file}: ${w}`)
        }
      }
    }
    expect(outside).toEqual([])
  })
})
