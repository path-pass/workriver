import type { Page } from '@playwright/test'
import { closeSync, openSync, readSync, watch } from 'node:fs'

// Observe the successful commit before asking for exactly this row. Watch
// before checking so the notification cannot be lost between check and wait.
export function untilEvent(path: string, done: (event: string[]) => boolean, exited?: Promise<never>) {
  const fd = openSync(path, 'r')
  let changes: ReturnType<typeof watch>
  const found = new Promise<void>((resolve, reject) => {
    const buffer = Buffer.alloc(16384)
    let partial = ''
    changes = watch(path, read)
    function read() {
      try {
        for (;;) {
          const n = readSync(fd, buffer)
          if (!n) return
          const lines = (partial + buffer.toString('utf8', 0, n)).split('\n')
          partial = lines.pop()!
          for (const line of lines) {
            const event = line.split(' ')
            if (['failed', 'retry', 'unsaved'].includes(event[1])) throw Error(line)
            if (done(event)) return resolve()
          }
        }
      } catch (e) { reject(e) }
    }
    read()
  })
  return (exited ? Promise.race([found, exited]) : found).finally(() => {
    changes?.close()
    closeSync(fd)
  })
}

export function card(page: Page, kind: string, held = false) {
  return page.evaluate(({ kind, held }) => new Promise<{ card: string; first: number; ready: number; inView?: number; frameMs?: number }>((ok, fail) => {
    const existing = new Set([...document.querySelectorAll('[data-message]')].map(e => e.getAttribute('data-message')))
    let first: number | undefined
    let id: string | undefined
    let inView: number | undefined, start: number | undefined, frames = 0
    const look = (at: number) => {
      start ??= at
      frames++
      const e = [...document.querySelectorAll('[data-card="approval"]')].find(e => {
        const m = e.closest<HTMLElement>('[data-message]')!.dataset.message
        return !existing.has(m!) && (!id || m === id) && e.querySelector('[data-ask="' + kind + '"]')
      })
      if (!e && id) return fail(Error('pending card disappeared: ' + id))
      const failed = e?.querySelector('[data-failed]')
      if (failed) return fail(Error('approval read failed: ' + failed.textContent))
      if (e?.querySelector('[data-settled]')) return fail(Error('request settled before accept'))
      if (e) {
        const button = e.querySelector<HTMLButtonElement>('[data-options] button[data-option="accept"]')
        const r = button?.getBoundingClientRect()
        const visible = r && button?.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
        const box = e.getBoundingClientRect()
        if (box.width && box.height && box.bottom > 0 && box.right > 0 && box.top < innerHeight && box.left < innerWidth) inView ??= Date.now()
        if (box.height && e.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2))) {
          if (first === undefined && held) {
            const decline = e.querySelector<HTMLButtonElement>('[data-option="decline"]')
            const d = decline?.getBoundingClientRect()
            if (!button?.disabled || !decline || decline.disabled || !d || !decline.contains(document.elementFromPoint(d.x + d.width / 2, d.y + d.height / 2))) {
              return fail(Error('decline unavailable or accept enabled before release'))
            }
            void (window as any).painted()
          }
          first ??= Date.now()
          id = e.closest<HTMLElement>('[data-message]')!.dataset.message!
        }
        if (first !== undefined && id && visible && button) {
          if (!button.disabled && e.querySelector(kind === 'file' ? '[data-change=""]' : '[data-tool]')) return ok({
            card: id, first, ready: Date.now(), inView, frameMs: frames > 1 ? (at - start) / (frames - 1) : undefined,
          })
        }
      }
      requestAnimationFrame(look)
    }
    requestAnimationFrame(look)
  }), { kind, held })
}
