// A card's load (page.md 6.2, R20): every trigger (the card opened, the 15 s timer, the page
// shown again, "try again") goes through one entry, so one request is in flight and one timer
// waits at a time; a cut or failed read is retried on the next tick.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../api/client'
import type { Load } from '../api/wire'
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
const refusal = new Refused(422, { kind: 'invalid', code: 'projects.machine_removed', params: {}, message: 'unused' })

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

it('visible_load reads once per 15 s and on resume, never hidden or folded', async () => {
  hidden = true
  act(() => root.render(<TooltipProvider><LoadPart machine="m" /></TooltipProvider>))
  act(() => vi.advanceTimersByTime(30_000))
  expect(svc.asked).toBe(0)
  show(false)
  expect(svc.asked).toBe(1)
  await answer(0, load)
  act(() => vi.advanceTimersByTime(14_999))
  expect(svc.asked).toBe(1)
  act(() => vi.advanceTimersByTime(1))
  expect(svc.asked).toBe(2)
  await answer(1, load)
  act(() => vi.advanceTimersByTime(15_000))
  expect(svc.asked).toBe(3)
  await answer(2, load)
  show(true)
  act(() => vi.advanceTimersByTime(30_000))
  expect(svc.asked).toBe(3)
  show(false)
  expect(svc.asked).toBe(4)
  await answer(3, load)
  act(() => root.render(null))
  show(true)
  show(false)
  act(() => vi.advanceTimersByTime(30_000))
  expect(svc.asked).toBe(4)
})

it.each(['machine.cut_off', 'machine.not_connected', 'machine.read_failed'])('visible_load replaces the last reading on %s', async code => {
  act(() => root.render(<TooltipProvider><LoadPart machine="far" /></TooltipProvider>))
  await answer(0, { ...load, samples: [{ at: 1, cpu: 12, mem_used: 1, mem_total: 2, swap_used: 0, swap_total: 0, disks: [] }] })
  expect(host.querySelector('[data-load-now]')).not.toBeNull()
  act(() => vi.advanceTimersByTime(15_000))
  await fail(1, new Refused(code === 'machine.read_failed' ? 503 : 422, { kind: code === 'machine.read_failed' ? 'unavailable' : 'invalid', code, params: { machine: 'far' }, message: 'unused' }))
  expect(host.querySelector('[data-failed]')).not.toBeNull()
  expect(host.querySelector('[data-load-now]')).toBeNull()
})

it.each(['machine.cut_off', 'machine.not_connected', 'machine.read_failed'])('visible_load recovers from %s at the next visible tick', async code => {
  act(() => root.render(<TooltipProvider><LoadPart machine="far" /></TooltipProvider>))
  await fail(0, new Refused(code === 'machine.read_failed' ? 503 : 422, { kind: code === 'machine.read_failed' ? 'unavailable' : 'invalid', code, params: { machine: 'far' }, message: 'unused' }))
  act(() => vi.advanceTimersByTime(15_000))
  expect(svc.asked).toBe(2)
  await answer(1, load)
  expect(host.querySelector('[data-failed]')).toBeNull()
  expect(host.textContent).toContain('No reading yet.')
})

it('visible_load ignores a late result for a card that has folded', async () => {
  act(() => root.render(<TooltipProvider><LoadPart machine="m" /></TooltipProvider>))
  act(() => root.render(<TooltipProvider><LoadPart machine="far" /></TooltipProvider>))
  await answer(1, load)
  await fail(0, refusal)
  expect(host.querySelector('[data-failed]')).toBeNull()
  expect(host.textContent).toContain('No reading yet.')
  act(() => vi.advanceTimersByTime(15_000))
  expect(svc.asked).toBe(3)
})

it('asks once while a read is in flight, whatever shows the page again, and waits on one timer', async () => {
  act(() => root.render(<TooltipProvider><LoadPart machine="m" /></TooltipProvider>))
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
  act(() => root.render(<TooltipProvider><LoadPart machine="m" /></TooltipProvider>))
  await fail(0, refusal)
  // The refusal's own words, by its code.
  expect(host.querySelector('[data-failed]')?.textContent).toContain(words.codes.projects_machine_removed)
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS * 4))
  show(true)
  show(false)
  expect(svc.asked).toBe(1)
  act(() => (host.querySelector('[data-act="tryAgain"]') as HTMLButtonElement).click())
  expect(svc.asked).toBe(2)
  await answer(1, load)
  expect(host.querySelector('[data-failed]')).toBeNull()
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS))
  expect(svc.asked).toBe(3)
})

it('keeps reading after a failure that is not a refusal', async () => {
  act(() => root.render(<TooltipProvider><LoadPart machine="m" /></TooltipProvider>))
  await fail(0, new Error('no answer'))
  act(() => vi.advanceTimersByTime(LOAD_EVERY_MS))
  expect(svc.asked).toBe(2)
})
