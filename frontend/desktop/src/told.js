/** Calls `f` with what the client told this document as `name`: at once with what it said before
 * this script ran (the client leaves it on the window), then with each new word. */
export function told(name, f) {
  if (window[name] !== undefined) f(window[name])
  window.addEventListener(name, e => f(e.detail))
}
