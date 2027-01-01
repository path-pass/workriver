/** Whether the page's window is the one the user is in: shown, and with the keyboard. One that is
 *  seen beside another application's, or behind a part of its own, is not. */
export const inFront = () => document.visibilityState === 'visible' && document.hasFocus()
