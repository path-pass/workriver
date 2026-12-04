import { afterEach, describe, expect, it } from 'vitest'
import { kept } from './kept'

const KEY = 'workriver.next.test'
const folds = (v: unknown) => (typeof v === 'object' && v !== null && !Array.isArray(v) ? (v as { left?: unknown }) : null)

afterEach(() => localStorage.removeItem(KEY))

describe('what this browser kept is read by one tolerant reader', () => {
  it('a damaged, missing or misshapen value is none, never an error', () => {
    for (const v of ['{', 'null', '"left"', '[1]', '']) {
      localStorage.setItem(KEY, v)
      expect(kept(KEY, folds)).toBeNull()
    }
    localStorage.removeItem(KEY)
    expect(kept(KEY, folds)).toBeNull()
  })

  it('a value of its shape is read', () => {
    localStorage.setItem(KEY, JSON.stringify({ left: true }))
    expect(kept(KEY, folds)).toEqual({ left: true })
  })
})
