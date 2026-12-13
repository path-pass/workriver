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
