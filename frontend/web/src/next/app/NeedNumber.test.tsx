// A needs-you number (page.md 4): none at zero or before an answer has it, the count up to
// 99, "99+" past it.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { NeedNumber } from './NeedNumber'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

it('draws nothing at zero or unknown, the count to 99, then 99+', () => {
  const host = document.createElement('div')
  const root = createRoot(host)
  const shown = (count: number | undefined) => {
    act(() => root.render(<NeedNumber count={count} />))
    return host.querySelector('[data-need]')?.textContent ?? null
  }
  expect([undefined, 0, 1, 99, 100, 2500].map(shown)).toEqual([null, null, '1', '99', '99+', '99+'])
  act(() => root.unmount())
})
