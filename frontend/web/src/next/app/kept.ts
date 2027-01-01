// What this browser kept (localStorage) is read here, by one tolerant reader: a value that
// cannot be read, is not JSON, or is not of its shape is none, and the page goes on with its
// default. A damaged value never stops the page from opening.
import { recall } from '@/lib/storage'

/** The text kept under `key`; null when there is none or it cannot be read. */
export const keptText = recall

/** The value kept under `key`, as `shape` reads it from its JSON; null when it is not one. */
export function kept<T>(key: string, shape: (v: unknown) => T | null): T | null {
  const text = recall(key)
  if (text === null) return null
  try {
    return shape(JSON.parse(text))
  } catch {
    return null
  }
}

/** An object's own fields, or null for anything else (null, an array, a string). */
export function record(v: unknown): Record<string, unknown> | null {
  return typeof v === 'object' && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : null
}
