// The page's own keys (page.md 13) are plain presses outside a field the user types in.

/** Whether a key press is in a field the user types in. */
export function typing(e: KeyboardEvent): boolean {
  const el = e.target as HTMLElement | null
  return !!el && (el.isContentEditable || el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT')
}

/** A press the page's own keys may take: no modifier but Shift, not in a field, no dialog open. */
export const plainKey = (e: KeyboardEvent) => !(e.metaKey || e.ctrlKey || e.altKey) && !typing(e) && !document.querySelector('[role="dialog"]')
