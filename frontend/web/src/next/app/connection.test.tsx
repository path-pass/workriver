// The strip at the page's foot (page.md 11): always there, one height; what it says and which
// message goes first. The page's stop on another build (wire.md 3) brings a reload control; the
// page loads again only on the user's click.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Stop } from '../api/build'
import { Refused } from '../api/client'
import { Live, READ_EVERY_MS } from '../api/live'
import { LiveContext } from '../api/useLive'
import { ConnectionStrip } from './Connection'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

it('says the service was updated once the page stops, and reloads only when the user asks', () => {
  const host = document.createElement('div')
  const root = createRoot(host)
  const stop = new Stop()
  const reloads: number[] = []
  const live = new Live({ hidden: () => false }, () => 0)
  act(() =>
    root.render(
      <LiveContext.Provider value={live}>
        <TooltipProvider><ConnectionStrip stop={stop} reload={() => void reloads.push(1)} /></TooltipProvider>
      </LiveContext.Provider>,
    ),
  )
  act(() => live.first())
  const strip = host.querySelector('[data-connection]')!
  const reload = () => strip.querySelector<HTMLButtonElement>('[data-act="reload"]')
  expect([strip.getAttribute('data-connection'), strip.querySelector('[role="status"]')!.textContent, reload()]).toEqual(['connected', 'connected', null])
  act(() => stop.stop())
  const line = host.querySelector('[data-connection="updated"]')!
  // The same strip, its words another's.
  expect(line).toBe(strip)
  expect(line.textContent).toContain('workriver was updated: reload this page')
  expect(reloads).toEqual([])
  act(() => reload()!.click())
  expect(reloads).toEqual([1])
  act(() => root.unmount())
})

it.each([
  ['older.start', 'desk-mini started an agent this data does not have'],
  ['older.delivery', 'an agent on desk-mini holds a message this data does not have'],
])('shows %s on the connection line until the pause ends', (code, proof) => {
  const host = document.createElement('div')
  const root = createRoot(host)
  const live = new Live({ hidden: () => false }, () => 0)
  live.first()
  const draw = (paused: boolean) => act(() => root.render(
    <LiveContext.Provider value={live}>
      <TooltipProvider><ConnectionStrip older={paused ? { code, params: { machine: 'desk-mini' } } : null} /></TooltipProvider>
    </LiveContext.Provider>,
  ))
  draw(true)
  const sentence = `This data is older than what machines have applied: ${proof}. Work assignments are paused, but you can still read everything.`
  const says = () => host.querySelector('[role="status"]')!.textContent
  expect(says()).toBe(sentence)
  expect(host.querySelector('[data-act]')).toBeNull()
  act(() => live.lost())
  expect(host.querySelectorAll('[role="status"]')).toHaveLength(1)
  expect(host.querySelector('[data-connection="lost"]')).not.toBeNull()
  expect(says()).toContain('Not connected')
  act(() => live.first())
  expect(says()).toBe(sentence)
  draw(false)
  expect(says()).toBe('connected')
  act(() => root.unmount())
})

it('gives the time of the last update received while not connected, not the time of the loss', () => {
  const host = document.createElement('div')
  const root = createRoot(host)
  const received = new Date(2026, 11, 26, 9, 5).getTime()
  const lost = new Date(2026, 11, 26, 9, 47).getTime()
  let now = received
  const live = new Live({ hidden: () => false }, () => now)
  const written = (t: number) => new Intl.DateTimeFormat('en', { dateStyle: 'medium', timeStyle: 'short' }).format(t)
  act(() => root.render(<LiveContext.Provider value={live}><TooltipProvider><ConnectionStrip /></TooltipProvider></LiveContext.Provider>))
  act(() => {
    live.first()
    live.notice({ kinds: [] })
  })
  now = lost
  act(() => live.lost())
  const line = host.querySelector('[data-connection="lost"]')!
  expect(line.textContent).toContain(`Last update received ${written(received)}`)
  expect(line.textContent).not.toContain(written(lost))
  act(() => root.unmount())
})

it('says that what is shown could not be read again, with a way to read it, until it is', async () => {
  const host = document.createElement('div')
  const root = createRoot(host)
  const live = new Live({ hidden: () => false }, () => 0)
  live.first()
  let fails = false
  let reads = 0
  live.open({
    kinds: ['work'],
    read: async () => {
      reads += 1
      if (fails) throw new Refused(500, { kind: 'broken', code: 'made.up', params: {}, message: 'the store is broken' })
    },
  })
  const draw = (paused: boolean) => act(async () => root.render(
    <LiveContext.Provider value={live}>
      <TooltipProvider><ConnectionStrip older={paused ? { code: 'older.start', params: { machine: 'desk-mini' } } : null} /></TooltipProvider>
    </LiveContext.Provider>,
  ))
  const interval = () => act(() => new Promise(r => setTimeout(r, READ_EVERY_MS + 20)))
  const says = () => [host.querySelector('[data-connection]')!.getAttribute('data-connection'), host.querySelector('[role="status"]')!.textContent]
  const again = () => host.querySelector<HTMLButtonElement>('[data-act="tryAgain"]')
  await draw(false)
  await interval()
  expect([...says(), again()]).toEqual(['connected', 'connected', null])
  fails = true
  await act(async () => live.notice({ kinds: ['work'] }))
  expect(says()).toEqual(['failed', 'Could not read again; what is shown may be old: the store is broken'])
  // It goes before a pause, and a lost stream before it: that one reads everything again itself.
  await draw(true)
  expect(says()[0]).toBe('failed')
  act(() => live.lost())
  expect([says()[0], again()]).toEqual(['lost', null])
  await act(async () => live.first())
  await interval()
  expect(says()[0]).toBe('failed')
  fails = false
  const before = reads
  await act(async () => again()!.click())
  await interval()
  expect([reads, says()[0], again()]).toEqual([before + 1, 'older', null])
  act(() => root.unmount())
})
