// The page's own keys (page.md 13) are plain presses outside a field the user types in.

/** Whether `at` is a field the user types in. */
export function typing(at: EventTarget | null): boolean {
  const el = at as HTMLElement | null
  return !!el && (el.isContentEditable || el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT')
}

/** What is typed on a list, open or not, finds one of its choices: a digit there is the list's. */
const finds = (e: KeyboardEvent) => e.key.length === 1 && e.target instanceof Element && e.target.closest('[role="combobox"], [role="listbox"]') !== null

/** A press the page's own keys may take: no modifier but Shift, not in a field or a list, no dialog open. */
export const plainKey = (e: KeyboardEvent) => !(e.metaKey || e.ctrlKey || e.altKey) && !typing(e.target) && !finds(e) && !document.querySelector('[role="dialog"]')
