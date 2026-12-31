// A desktop notification of the browser, for both pages: off until the user turns it on in
// settings, which asks the browser's permission then.

import { fit, pieces } from '@/content/visible'

const NOTIFY = 'workriver.notify'
/** Whether the user asked to be notified (off until they turn it on in Settings). */
export function notifyWanted() { try { return localStorage.getItem(NOTIFY) === '1' } catch { return false } }
/** Whether the user is notified: `on` when they asked for it and the browser allows it now;
 *  `refused` when it does not, whatever they asked for; `off` else, also while it was never asked. */
export function notifyState(): 'on' | 'off' | 'refused' {
  const may = typeof Notification === 'undefined' ? 'denied' : Notification.permission
  if (may === 'denied') return 'refused'
  return may === 'granted' && notifyWanted() ? 'on' : 'off'
}
/** Turns notifying on (asking the browser's permission) or off; says whether it is on. Refused, what
 *  the user asked for before is kept: it holds again once the browser or the system allows it. */
export async function wantNotify(on: boolean): Promise<boolean> {
  let ok = on && typeof Notification !== 'undefined'
  if (ok && Notification.permission !== 'granted') ok = (await Notification.requestPermission()) === 'granted'
  if (ok || !on) try { localStorage.setItem(NOTIFY, ok ? '1' : '0') } catch { /* not remembered; still applies now */ }
  return ok
}
/** The most characters (code points) a notification's title or body has: what is past it is cut to "…". */
export const NOTICE_CHARS = 200

/**
 * `s` cut to NOTICE_CHARS code points, "…" the last when it is cut: never a character split, nor
 * a mark of visible() (`⟨U+202E⟩`), which is kept whole or left out.
 */
function bounded(s: string): string {
  return [...s].length <= NOTICE_CHARS ? s : fit(pieces(s), NOTICE_CHARS - 1).join('') + '…'
}

/**
 * One notification per `key`, its title and body each cut to one bound (NOTICE_CHARS); the one shown, or null when none is. Clicking brings this tab
 * forward and does `open` when given. `stay`: it stays until clicked (on macOS when the
 * browser's notification style is Alerts): the old page's agent waiting in its terminal; a
 * machine alert and a row of the new page's "needs you" use the browser's default.
 */
export function notify(title: string, body: string | undefined, key: string, o: { open?: () => void; stay: boolean }): Notification | null {
  if (!notifyWanted() || typeof Notification === 'undefined' || Notification.permission !== 'granted') return null
  const n = new Notification(bounded(title), { body: body === undefined ? undefined : bounded(body), tag: `workriver:${key}`, ...(o.stay && { requireInteraction: true }) })
  n.onclick = () => { window.focus(); o.open?.(); n.close() }
  return n
}
