import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it, vi } from 'vitest'
import { ManagerLine } from '../projects/ManagerLine'
import * as calls from './calls'
import { Refused } from './client'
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

  it('pressing start again twice sends one manager start and shows its refusal on the row', async () => {
    const host = document.createElement('div')
    const root = createRoot(host)
    let refuse!: (error: Error) => void
    const pending = new Promise<never>((_, reject) => { refuse = reject })
    const start = vi.spyOn(calls, 'startManagerAgain').mockReturnValue(pending)
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    try {
      await act(() => root.render(createElement(ManagerLine, { manager: null, project: 'example' })))
      const button = host.querySelector('button')!
      act(() => {
        button.click()
        button.click()
      })
      expect(start).toHaveBeenCalledExactlyOnceWith('example')
      expect(button.disabled).toBe(true)
      await act(async () => refuse(new Refused(422, { kind: 'invalid', code: 'test.refused', params: {}, message: 'manager start refused' })))
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('manager start refused')
      expect(button.disabled).toBe(false)
    } finally {
      act(() => root.unmount())
      start.mockRestore()
      vi.unstubAllGlobals()
    }
  })
})
