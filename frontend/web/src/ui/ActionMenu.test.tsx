// An open menu keeps its items as it opened (page.md 10), whatever its caller offers meanwhile.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { ActionItem, ActionMenu } from './ActionMenu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root, host: HTMLDivElement, done: string[]
beforeEach(() => {
  done = []
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const names = (...all: string[]): ReactNode => all.map(n => <ActionItem key={n} onAct={() => done.push(n)}>{n}</ActionItem>)
const offer = (items: ReactNode) =>
  act(async () => root.render(<ActionMenu align="start" className="w-48" trigger={<button type="button" data-open="">⋯</button>} items={items} />))
const opener = () => host.querySelector<HTMLButtonElement>('[data-open]')
const press = (b: HTMLElement) => act(async () => b.click())
const shown = () => [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')]

it('keeps the items it opened with until it closes, and offers what there is when opened again', async () => {
  await offer(names('one', 'two', 'three'))
  await press(opener()!)
  await offer(names('one', 'three', 'four'))
  expect(shown().map(b => b.textContent)).toEqual(['one', 'two', 'three'])
  await press(shown()[1]!)
  expect(done).toEqual(['two'])
  expect(shown()).toEqual([])
  await press(opener()!)
  expect(shown().map(b => b.textContent)).toEqual(['one', 'three', 'four'])
})

it('stays while open when nothing is offered any more; closed, there is no menu', async () => {
  await offer(names('one'))
  await press(opener()!)
  await offer(null)
  await press(shown()[0]!)
  expect(done).toEqual(['one'])
  expect(opener()).toBeNull()
})

it('an item that writes waits for the write on its way, and no longer than that, in the open menu', async () => {
  const draw = (busy: boolean) =>
    act(async () =>
      root.render(
        <ActionMenu align="start" className="w-48" busy={busy} trigger={<button type="button" data-open="">⋯</button>} items={<><ActionItem onAct={() => {}}>read</ActionItem><ActionItem writes onAct={() => {}}>write</ActionItem></>} />,
      ),
    )
  const off = () => shown().map(b => b.disabled)
  await draw(true)
  await press(opener()!)
  expect(off()).toEqual([false, true])
  await draw(false)
  expect(off()).toEqual([false, false])
  await draw(true)
  expect(off()).toEqual([false, true])
})
