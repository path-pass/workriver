// A card's load (page.md 6.2, R20): every trigger (the card opened, the 15 s timer, the page
// shown again, "try again") goes through one entry, so one request is in flight and one timer
// waits at a time; a refusal ends the reading until the reader asks again.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused } from '../api/client'
import type { Load } from '../api/types'
import { LOAD_EVERY_MS, LoadPart } from './Card'
import words from '@/i18n/next/api/en'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ asked: 0, answers: [] as ((v: unknown) => void)[], fails: [] as ((e: unknown) => void)[] }))
vi.mock('../api/calls', () => ({
  load: () => {
    svc.asked++
    return new Promise((ok, fail) => {
      svc.answers.push(ok)
      svc.fails.push(fail)
    })
  },
}))

const load: Load = { step_seconds: 5, samples: [], error: null }
const refusal = new Refused(422, { kind: 'invalid', code: 'machine.elsewhere', params: {}, message: 'read on that machine' })

let root: Root, host: HTMLDivElement, hidden: boolean
beforeEach(() => {
  vi.useFakeTimers()
  svc.asked = 0
  svc.answers = []
  svc.fails = []
  hidden = false
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => (hidden ? 'hidden' : 'visible'))
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

const show = (h: boolean) =>
  act(() => {
    hidden = h
    document.dispatchEvent(new Event('visibilitychange'))
  })
const answer = (k: number, v: unknown) => act(async () => svc.answers[k](v))
const fail = (k: number, e: unknown) => act(async () => svc.fails[k](e))

it('asks once while a read is in flight, whatever shows the page again, and waits on one timer', async () => {
  act(() => root.render(<LoadPart machine="m" />))
  expect(svc.asked).toBe(1)
  show(true)
  show(false)
  show(true)
  show(false)
  expect(svc.asked).toBe(1)
  await answer(0, load)
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS))
  expect(svc.asked).toBe(2)
  await answer(1, load)
  // Shown again while a timer waits: one read now, and the old timer is gone.
  show(true)
  show(false)
  expect(svc.asked).toBe(3)
  await answer(2, load)
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS))
  expect(svc.asked).toBe(4)
})

it('ends on a refusal, says its words, and reads again only when asked', async () => {
  act(() => root.render(<LoadPart machine="m" />))
  await fail(0, refusal)
  // The refusal's own words, by its code.
  expect(host.querySelector('[data-failed]')?.textContent).toContain(words.codes.machine_elsewhere)
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS * 4))
  show(true)
  show(false)
  expect(svc.asked).toBe(1)
  act(() => (host.querySelector('[data-failed] button') as HTMLButtonElement).click())
  expect(svc.asked).toBe(2)
  await answer(1, load)
  expect(host.querySelector('[data-failed]')).toBeNull()
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS))
  expect(svc.asked).toBe(3)
})

it('keeps reading after a failure that is not a refusal', async () => {
  act(() => root.render(<LoadPart machine="m" />))
  await fail(0, new Error('no answer'))
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS))
  expect(svc.asked).toBe(2)
})
