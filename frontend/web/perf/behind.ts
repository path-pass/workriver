// The test writer appends a made-up history while the machine is down.
// Same bodies as tests/link/day.rs. Never change a row or advance a copy by hand.
import { readdirSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { strict as assert } from 'node:assert'

export function history(data: string, first: string, count: number, rows: number, scroll = false, selected?: string[]) {
  const ids = selected ?? readdirSync(join(data, 'agents')).filter(id => id !== first && id.length === 36)
  const heads = new Map<string, number>()
  if (!count) return heads
  for (const id of [first, ...ids].slice(0, count)) {
    const db = new DatabaseSync(join(data, 'agents', id, 'output.sqlite'))
    try {
      const { seq, generation } = db.prepare('SELECT seq,generation FROM event ORDER BY seq DESC LIMIT 1').get()!
      const r = db.prepare(`WITH RECURSIVE n(i) AS (VALUES (1) UNION ALL SELECT i+1 FROM n WHERE i<?1)
        INSERT INTO event(generation,turn,kind,at,body)
        SELECT ?2, (i-1)/15+1, iif(?4=0 AND i%8=1,'delta','message'),
        strftime('%Y-%m-%dT%H:%M:%fZ','2026-01-01',printf('+%.1f seconds',(i-1)*0.4)),
        iif(?4=0 AND i=?1-1, ?3, printf('{"text":"%0117d"}', i)) FROM n`).run({ 1: rows, 2: generation, 4: Number(scroll), 3: '"' + 'x'.repeat(4194303) + '"' })
      assert.equal(r.changes, rows)
      heads.set(id, Number(seq) + rows)
    } finally { db.close() }
  }
  assert.equal(heads.size, count)
  return heads
}
