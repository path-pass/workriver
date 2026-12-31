// The settings' switch of desktop notifications: on while the user wants them and the browser or
// the system allows them; refused, it is off and the settings say so, naming neither alone.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { notifyWanted } from '@/attention/notice'
import { Settings } from './Settings'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root
beforeEach(() => { localStorage.clear(); root = createRoot(document.createElement('div')) })
afterEach(() => { act(() => root.unmount()); vi.unstubAllGlobals(); localStorage.clear() })

const draw = (open: boolean) => act(async () => root.render(<Settings open={open} onOpenChange={() => {}} />))
const dialog = () => document.querySelector('[role="dialog"]')!
const notify = () => [...dialog().querySelectorAll('label')].find(l => l.textContent!.toLowerCase().includes('notification'))!.querySelector<HTMLButtonElement>('[role="switch"]')!
/** What the settings show: the switch, and whether they say that notifications are refused. */
const shown = () => ({ on: notify().getAttribute('aria-checked') === 'true', refused: dialog().textContent!.includes(REFUSED) })
/** The browser's permission; asked, the user's answer is `answer`. */
const permits = (permission: NotificationPermission, answer = permission) => {
  const n = { permission, requestPermission: () => Promise.resolve((n.permission = answer)) }
  vi.stubGlobal('Notification', n)
}
/** Turns the switch on where the user's answer is `answer`. */
async function turnedOn(answer: NotificationPermission) {
  permits('default', answer)
  await draw(true)
  await act(async () => notify().click())
}
const REFUSED = 'The browser or the system does not allow notifications for this page.'

it('stays off and says so when notifications are refused', async () => {
  await turnedOn('denied')
  expect(shown()).toEqual({ on: false, refused: true })
  expect(notifyWanted()).toBe(false)
})

it('is on when they are allowed', async () => {
  await turnedOn('granted')
  expect(shown()).toEqual({ on: true, refused: false })
  expect(notifyWanted()).toBe(true)
})

it.each([['denied', true], ['default', false]] as const)('opened after the permission was taken away (%s), it is off; allowed again, it is on by itself', async (permission, refused) => {
  await turnedOn('granted')
  await draw(false)
  permits(permission)
  await draw(true)
  expect(shown()).toEqual({ on: false, refused })
  // The user goes to the system's settings, with these open, and comes back.
  permits('granted')
  await act(async () => void window.dispatchEvent(new Event('focus')))
  expect(shown()).toEqual({ on: true, refused: false })
  permits(permission)
  await act(async () => void window.dispatchEvent(new Event('focus')))
  expect(shown()).toEqual({ on: false, refused })
})

it('as the user comes back, an answer that reaches the page a moment after the focus is shown too', async () => {
  await turnedOn('granted')
  permits('denied')
  await draw(false)
  await draw(true)
  vi.useFakeTimers()
  await act(async () => void window.dispatchEvent(new Event('focus')))
  expect(shown()).toEqual({ on: false, refused: true })
  // The desktop client asks the system as it comes to the front, and hears it after the page does.
  permits('granted')
  await act(async () => void vi.advanceTimersByTime(1000))
  expect(shown()).toEqual({ on: true, refused: false })
  // Once, and no more until the next focus.
  expect(vi.getTimerCount()).toBe(0)
  vi.useRealTimers()
})

it('the wish is kept through a refusal: turned on again in vain, it is on once they are allowed', async () => {
  await turnedOn('granted')
  permits('denied')
  await act(async () => void window.dispatchEvent(new Event('focus')))
  await act(async () => notify().click())
  expect(shown()).toEqual({ on: false, refused: true })
  permits('granted')
  await act(async () => void window.dispatchEvent(new Event('focus')))
  expect(shown()).toEqual({ on: true, refused: false })
  // Turned off, it is off.
  await act(async () => notify().click())
  expect([shown().on, notifyWanted()]).toEqual([false, false])
})
