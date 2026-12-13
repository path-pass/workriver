import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Prose } from './text'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

it('a failed Markdown import leaves the output readable and allows a fresh attempt', async () => {
  const host = document.createElement('div')
  const root = createRoot(host)
  vi.doMock('@/content/Markdown', () => { throw new Error('renderer unavailable') })
  try {
    await act(async () => root.render(<Prose text="**record**" />))
    await act(async () => { await vi.dynamicImportSettled() })
    expect(host.textContent).toContain('**record**')
    expect(host.querySelector('[role=alert]')).not.toBeNull()

    vi.doUnmock('@/content/Markdown')
    act(() => host.querySelector<HTMLButtonElement>('[data-failed] button')!.click())
    await act(async () => { await vi.dynamicImportSettled() })
    expect(host.querySelector('[role=alert]')).toBeNull()
    expect(host.querySelector('strong')?.textContent).toBe('record')
  } finally {
    act(() => root.unmount())
    vi.doUnmock('@/content/Markdown')
  }
})
