// A desktop notification of the browser, for both pages: off until the user turns it on in
// settings, which asks the browser's permission then.

const NOTIFY = 'workriver.notify'
/** Whether the user asked to be notified (off until they turn it on in Settings). */
export function notifyWanted() { try { return localStorage.getItem(NOTIFY) === '1' } catch { return false } }
/** Turns notifying on (asking the browser's permission) or off; says whether it is on. */
export async function wantNotify(on: boolean): Promise<boolean> {
  let ok = on && typeof Notification !== 'undefined'
  if (ok && Notification.permission !== 'granted') ok = (await Notification.requestPermission()) === 'granted'
  try { localStorage.setItem(NOTIFY, ok ? '1' : '0') } catch { /* not remembered; still applies now */ }
  return ok
}
/**
 * One notification per `key`. Clicking brings this tab forward and does `open` when given.
 * An agent's terminal-wait notification with an `open` action stays until clicked (on macOS when the
 * browser's notification style is Alerts). Machine alerts use the browser's default.
 */
export function notify(title: string, body: string | undefined, key: string, open?: () => void) {
  if (!notifyWanted() || typeof Notification === 'undefined' || Notification.permission !== 'granted') return
  const n = new Notification(title, { body, tag: `workriver:${key}`, ...(open && { requireInteraction: true }) })
  n.onclick = () => { window.focus(); open?.(); n.close() }
}
