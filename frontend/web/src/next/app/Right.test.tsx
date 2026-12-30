import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import type { Message } from '../api/messages'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const message: Message = {
  id: 'm1', project: 'p', place: { channel: { kind: 'project', id: 'p' }, root: null }, author: { kind: 'user' },
  kind: 'text', text: '**report**', long: false, record: null, recipient: 'manager', created_at: '2026-12-10T08:00:00Z',
  pos: 1, replies: 0, replies_shown: 0, draft: null, attachments: [],
}
vi.mock('../api/calls', () => ({
  project: async () => ({ project: { title: 'Project' } }),
  liveAgents: async () => [],
  beginnings: async () => [message],
  chat: async () => ({ messages: [message], upto: '1' }),
  unread: async () => ({ items: [] }),
}))

afterEach(() => {
  vi.useRealTimers()
  vi.doUnmock('@/content/Markdown')
})

it.each(['loaded', 'failed', 'late'])('a conversation opens with names already read and Markdown %s', async how => {
  // A fresh page has no cached renderer. Hold just the script while the reads finish.
  vi.resetModules()
  const { Right } = await import('./Right')
  const { Live } = await import('../api/live')
  const { LiveContext } = await import('../api/useLive')
  const { Outboxes, OutboxesContext } = await import('../chat/outbox')
  let release!: () => void
  const script = new Promise<void>(ok => { release = ok })
  vi.doMock('@/content/Markdown', async () => {
    await script
    if (how === 'failed') throw new Error('renderer unavailable')
    return vi.importActual('@/content/Markdown')
  })
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  const live = new Live({ hidden: () => false }, () => 0)
  const outboxes = new Outboxes()
  const row = () => host.querySelector('[data-message="m1"]')
  vi.useFakeTimers()
  const show = (thread?: string) => act(async () => root.render(
    <TooltipProvider>
      <LiveContext.Provider value={live}>
        <OutboxesContext.Provider value={outboxes}>
          <Right address={{ kind: 'project', project: 'p', thread }} conversation={{ project: 'p' }} />
        </OutboxesContext.Provider>
      </LiveContext.Provider>
    </TooltipProvider>,
  ))
  try {
    await show()
    await act(() => vi.advanceTimersByTimeAsync(how === 'late' ? 1999 : 0))
    expect(host.querySelector('textarea')).not.toBeNull()
    expect(row()).toBeNull()
    if (how === 'late') {
      await act(() => vi.advanceTimersByTimeAsync(1))
      expect(row()?.textContent).toContain('**report**')
    }
    await act(async () => { release(); await vi.dynamicImportSettled() })
    if (how === 'failed') {
      expect(row()?.textContent).toContain('**report**')
      expect(row()?.querySelector('[data-failed] button')).not.toBeNull()
      // A new view can try again even if the first one never did.
      vi.doUnmock('@/content/Markdown')
      await show('m1')
      await act(async () => { await vi.dynamicImportSettled() })
    }
    expect(row()?.querySelector('strong')?.textContent).toBe('report')
  } finally {
    release()
    act(() => root.unmount())
    host.remove()
  }
})
