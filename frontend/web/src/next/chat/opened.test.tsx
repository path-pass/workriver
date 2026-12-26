// What a row's reader opened, kept outside the row (opened.ts): a part put back to its default
// keeps nothing.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Opened, OpenedContext, useOpened } from './opened'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

describe('a row’s opened parts (page.md 7.1)', () => {
  it('a part opened and closed again keeps nothing', () => {
    const opened = new Opened()
    let set: (v: boolean) => void = () => {}
    function Part() {
      const [open, setOpen] = useOpened('m1', 'request', false)
      set = setOpen
      return <span>{String(open)}</span>
    }
    const host = document.createElement('div')
    const root = createRoot(host)
    act(() =>
      root.render(
        <OpenedContext.Provider value={opened}>
          <Part />
        </OpenedContext.Provider>,
      ),
    )
    act(() => set(true))
    expect(opened.get('m1', 'request')).toBe(true)
    expect(host.textContent).toBe('true')
    act(() => set(false))
    expect(host.textContent).toBe('false')
    expect(opened.get('m1', 'request'), 'nothing kept for a part at its default').toBeUndefined()
    act(() => root.unmount())
  })
})
