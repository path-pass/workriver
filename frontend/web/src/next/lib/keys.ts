// The page's own keys (page.md 13) are plain presses outside a field the user types in; those that
// answer a form act from inside it.
import type { KeyboardEvent as Pressed } from 'react'
import { ofInputMethod } from '@/lib/keys'

/**
 * Enter pressed in a form with an "Answer": with Cmd or Ctrl it answers. Held down it is one press,
 * on the button too, but where it `writes` lines. What a file opens into is not in the form, though
 * its keys come by here.
 */
export function answerKeys(e: Pressed, answer: () => void, writes = false) {
  if (e.key !== 'Enter' || ofInputMethod(e.nativeEvent) || !e.currentTarget.contains(e.target as Node)) return
  const sends = e.metaKey || e.ctrlKey
  if (sends || (e.repeat && !writes)) e.preventDefault()
  if (sends && !e.repeat) answer()
}

/** Whether `at` is a field the user types in. */
export function typing(at: EventTarget | null): boolean {
  const el = at as HTMLElement | null
  return !!el && (el.isContentEditable || el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT')
}

/** What is typed on a list, open or not, finds one of its choices: a digit there is the list's. */
const finds = (e: KeyboardEvent) => e.key.length === 1 && e.target instanceof Element && e.target.closest('[role="combobox"], [role="listbox"]') !== null

/** A press the page's own keys may take: no modifier but Shift, not in a field or a list, no dialog open. */
export const plainKey = (e: KeyboardEvent) => !(e.metaKey || e.ctrlKey || e.altKey) && !typing(e.target) && !finds(e) && !document.querySelector('[role="dialog"]')
