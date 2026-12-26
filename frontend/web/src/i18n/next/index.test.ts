import { describe, expect, it } from 'vitest'
import { NAMESPACES } from './index'

type Dict = { [k: string]: string | Dict }

/** Every leaf's key, a plural's `_one`/`_other` as the key without them, and its text. */
function leaves(d: Dict, p = ''): Map<string, string[]> {
  const out = new Map<string, string[]>()
  for (const [k, v] of Object.entries(d)) {
    if (typeof v === 'string') {
      const key = p + k.replace(/_(one|other)$/, '')
      out.set(key, [...(out.get(key) ?? []), v])
    } else for (const [k2, v2] of leaves(v, `${p}${k}.`)) out.set(k2, v2)
  }
  return out
}
const holes = (texts: string[]) => [...new Set(texts.flatMap(s => [...s.matchAll(/\{\{(\w+)\}\}/g)].map(m => m[1])))].sort()

describe("the new page's dictionaries", () => {
  it('has the namespaces of src/next/', () => {
    expect(Object.keys(NAMESPACES).sort()).toEqual(['agents', 'api', 'app', 'attachments', 'attention', 'chat', 'code', 'intents', 'machines', 'projects'])
  })
  it('call what only the user can do by one word, in its panel, its thread and its notification', () => {
    for (const lang of ['en', 'zh-CN', 'ja'] as const) {
      const word = leaves(NAMESPACES.intents[lang]).get('kind.gate')![0]!.toLowerCase()
      expect(leaves(NAMESPACES.chat[lang]).get('head.kinds.gate')).toEqual([word])
      expect(leaves(NAMESPACES.attention[lang]).get('notify.gate')![0]!.toLowerCase()).toContain(word)
    }
  })
  for (const [ns, langs] of Object.entries(NAMESPACES)) {
    it(`${ns}: en, zh-CN and ja are in step (keys, no empty text, the same placeholders)`, () => {
      expect(Object.keys(langs).sort()).toEqual(['en', 'ja', 'zh-CN'])
      const en = leaves(langs.en)
      for (const lang of ['zh-CN', 'ja'] as const) {
        const other = leaves(langs[lang])
        expect([...other.keys()].sort(), `${ns} ${lang}`).toEqual([...en.keys()].sort())
        for (const [k, texts] of other) {
          for (const s of texts) expect(s.trim(), `${ns}.${k} ${lang}`).not.toBe('')
          expect(holes(texts), `${ns}.${k} ${lang}`).toEqual(holes(en.get(k)!))
        }
      }
    })
  }
})
