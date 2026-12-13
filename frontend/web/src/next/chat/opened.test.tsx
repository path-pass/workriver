// What a row's reader opened, kept outside the row (opened.ts): a part put back to its default
// keeps nothing.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { NO_VERDICT, Verdicts } from './cards/Gate'
import { Opened, OpenedContext, useOpened } from './opened'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

describe('a row’s opened parts (page.md 7.1)', () => {
  it('a bounded list forgets the oldest choice only when another open part needs its place', () => {
    const opened = new Opened(2)
    opened.set('1', 'body', true)
    opened.set('2', 'input', true)
    opened.set('2', 'input', undefined)
    opened.set('2', 'output', true)
    expect(opened.get('1', 'body')).toBe(true)
    opened.set('2', 'input', true)
    expect(opened.get('1', 'body')).toBeUndefined()
    expect(opened.get('2', 'output')).toBe(true)
    expect(opened.get('2', 'input')).toBe(true)
  })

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

  it('a gate’s verdict opened to fail and cancelled with nothing written keeps nothing', () => {
    const opened = new Opened()
    function Gate() {
      return <Verdicts task="t1" off={false} took={() => {}} draft={useOpened('m1', 'verdict', NO_VERDICT)} />
    }
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    act(() =>
      root.render(
        <OpenedContext.Provider value={opened}>
          <Gate />
        </OpenedContext.Provider>,
      ),
    )
    const button = (n: number) => host.querySelectorAll('button')[n] as HTMLButtonElement
    act(() => button(1).click())
    expect(opened.get('m1', 'verdict')).toEqual({ failing: true, why: '' })
    act(() => button(1).click())
    expect(host.querySelectorAll('textarea')).toHaveLength(0)
    expect(opened.get('m1', 'verdict'), 'nothing kept for a verdict at its default').toBeUndefined()
    act(() => root.unmount())
    host.remove()
  })
})
