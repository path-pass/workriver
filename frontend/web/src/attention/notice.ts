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
 * One notification per `key`; the one shown, or null when none is. Clicking brings this tab
 * forward and does `open` when given. `stay`: it stays until clicked (on macOS when the
 * browser's notification style is Alerts): the old page's agent waiting in its terminal; a
 * machine alert and a row of the new page's "needs you" use the browser's default.
 */
export function notify(title: string, body: string | undefined, key: string, o: { open?: () => void; stay: boolean }): Notification | null {
  if (!notifyWanted() || typeof Notification === 'undefined' || Notification.permission !== 'granted') return null
  const n = new Notification(title, { body, tag: `workriver:${key}`, ...(o.stay && { requireInteraction: true }) })
  n.onclick = () => { window.focus(); o.open?.(); n.close() }
  return n
}
