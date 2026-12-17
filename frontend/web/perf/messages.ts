// Items 6, 7, 9 and 20. Sample the DOM on the page's clock even if the post
// has not answered yet. A final state never substitutes for "in progress".
import { expect, type Page } from '@playwright/test'
import { setTimeout as delay } from 'node:timers/promises'
import { DatabaseSync } from 'node:sqlite'
import { Agent, request } from 'node:http'

export function own(page: Page, end: number, hold: boolean) {
  return page.evaluate(async ({ text, end }) => {
    const box = document.querySelector<HTMLTextAreaElement>('[data-box]')!
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(box, text)
    box.setSelectionRange(text.length, text.length)
    box.dispatchEvent(new Event('input', { bubbles: true }))
    const start = Date.now()
    box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
    let own: number | undefined
    let written: number | undefined
    for (;;) {
      await new Promise(requestAnimationFrame)
      const row = [...document.querySelectorAll<HTMLElement>('[data-conversation-list] [data-message]')].find(e => e.textContent?.includes(text))
      if (Date.now() >= end) return { start, own, written }
      if (!row) continue
      const r = row.getBoundingClientRect()
      if (!row.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))) continue
      own ??= Date.now() - start
      const id = row.dataset.message!
      if (!id.startsWith('draft:')) written ??= Date.now() - start
      if (row.querySelector('[data-state="in_progress"]')) return { start, id, own, written, progress: Date.now() - start }
      if (row.querySelector('[data-state="took_effect"], [data-state="did_not_take_effect"]')) throw Error('in progress not observed')
    }
  }, { text: 'mine' + crypto.randomUUID().replaceAll('-', '') + (hold ? ' hold' : ' slow'), end })
}

// One independent request per scheduled post. Cap in-flight sockets so that
// even when the writer falls behind we measure its work and the client queue
// separately. No retry. "finish" means Node handed the body to the OS.
export async function traffic(origin: string, source: { token: string; place: string; author?: string }, main: string, start: number, seconds: number, rate: number) {
  const prefix = 'load' + crypto.randomUUID().replaceAll('-', '') + '-'
  const sockets = 32
  const agent = new Agent({ keepAlive: true, maxSockets: sockets, maxFreeSockets: sockets })
  const started: number[] = []
  const assigned: number[] = []
  const sent: number[] = []
  const answered: number[] = []
  const now = () => Date.now() - start
  function post(i: number) {
    started.push(now())
    return new Promise<string | number>(done => {
      const body = JSON.stringify({ place: source.place, text: prefix + i + ' reply' })
      const req = request(origin + '/api/chat/post', {
        method: 'POST', agent,
        headers: { authorization: 'Bearer ' + source.token, 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) },
      }, res => {
        res.on('error', e => done(String(e)))
        res.on('end', () => { answered[i] = now(); done(res.statusCode!) })
        res.resume()
      })
      req.on('socket', () => { assigned[i] = now() })
      req.on('finish', () => { sent[i] = now() })
      req.on('error', e => done(String(e)))
      req.end(body)
    })
  }
  const writes = []
  try {
    for (let i = 0; i < rate * seconds; i++) {
      const left = i * 1000 / rate - now()
      if (left > 0) await delay(left)
      writes.push(post(i))
    }
    const status = await Promise.all(writes)
    const failures = status.filter(code => code !== 200)
    const errors = Object.fromEntries([...new Set(failures)].map(code => [String(code), failures.filter(c => c === code).length]))
    const db = new DatabaseSync(main, { readOnly: true })
    try {
      const records = db.prepare(`SELECT m.id, m.text, m.author, m.recipient, d.thing_id
        FROM message m LEFT JOIN delivery d ON d.thing_id=m.id WHERE m.text GLOB ?`).all(prefix + '*')
      if (source.author) {
        expect(records.every(r => r.author === source.author), 'load author').toBe(true)
        expect(records.every(r => r.recipient === null && r.thing_id === null), 'no deliveries for the write load').toBe(true)
      }
      const ids = new Map(records.map(r => [String(r.id), Number(String(r.text).slice(prefix.length).split(' ')[0])] as const))
      expect(new Set(ids.values()).size).toBe(ids.size)
      return { sockets, started, assigned, sent, answered, ids, errors }
    } finally { db.close() }
  } finally { agent.destroy() }
}
