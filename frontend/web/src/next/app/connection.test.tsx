// The page's stop on another build (wire.md 3): one fixed line with a reload control, drawn
// once the page stops, in place of the connection bar; the page loads again only on the
// user's click.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Stop } from '../api/build'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import { ConnectionBar } from './Connection'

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
        <ConnectionBar stop={stop} reload={() => void reloads.push(1)} />
      </LiveContext.Provider>,
    ),
  )
  expect(host.querySelector('[data-connection]')).toBeNull()
  act(() => stop.stop())
  const line = host.querySelector('[data-connection="updated"]')!
  expect(line.textContent).toContain('workriver was updated: reload this page')
  expect(reloads).toEqual([])
  act(() => line.querySelector<HTMLButtonElement>('[data-reload]')!.click())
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
      <ConnectionBar older={paused ? { code, params: { machine: 'desk-mini' } } : null} />
    </LiveContext.Provider>,
  ))
  draw(true)
  const sentence = `This data is older than what machines have applied: ${proof}. Work assignments are paused, but you can still read everything.`
  expect(host.textContent).toBe(sentence)
  expect(host.querySelector('button')).toBeNull()
  // A machine name may be one long word.
  expect(host.querySelector('[role="status"]')!.classList.contains('wrap-anywhere')).toBe(true)
  act(() => live.lost())
  expect(host.querySelectorAll('[role="status"]')).toHaveLength(1)
  expect(host.querySelector('[data-connection="lost"]')).not.toBeNull()
  expect(host.textContent).toContain('Not connected')
  act(() => live.first())
  expect(host.textContent).toBe(sentence)
  draw(false)
  expect(host.querySelector('[role="status"]')).toBeNull()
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
  act(() => root.render(<LiveContext.Provider value={live}><ConnectionBar /></LiveContext.Provider>))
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
