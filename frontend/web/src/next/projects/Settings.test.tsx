// The settings' switch of desktop notifications: on once the browser or the system allows them;
// refused, it stays off and the settings say so, naming neither alone.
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

/** Turns the switch on where the user's answer is `answer`; the dialog. */
async function turnedOn(answer: NotificationPermission) {
  vi.stubGlobal('Notification', { permission: 'default', requestPermission: () => Promise.resolve(answer) })
  await act(async () => root.render(<Settings open onOpenChange={() => {}} />))
  const dialog = document.querySelector('[role="dialog"]')!
  const label = [...dialog.querySelectorAll('label')].find(l => l.textContent!.toLowerCase().includes('notification'))!
  const notify = label.querySelector<HTMLButtonElement>('[role="switch"]')!
  await act(async () => notify.click())
  return { dialog, notify }
}
const REFUSED = 'The browser or the system does not allow notifications for this page.'

it('stays off and says so when notifications are refused', async () => {
  const { dialog, notify } = await turnedOn('denied')
  expect(notify.getAttribute('aria-checked')).toBe('false')
  expect(dialog.textContent).toContain(REFUSED)
  expect(notifyWanted()).toBe(false)
})

it('is on when they are allowed', async () => {
  const { dialog, notify } = await turnedOn('granted')
  expect(notify.getAttribute('aria-checked')).toBe('true')
  expect(dialog.textContent).not.toContain(REFUSED)
  expect(notifyWanted()).toBe(true)
})
