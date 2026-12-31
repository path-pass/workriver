// What the keyboard gives the page, for both of its versions.

/**
 * Whether a press belongs to an input method: it picks, confirms or gives up the word being
 * written, and does nothing in the page. WebKit ends the composition before the key that confirms
 * it, which then says `isComposing` false and only `keyCode` 229.
 */
export const ofInputMethod = (e: KeyboardEvent) => e.isComposing || e.keyCode === 229

/** Whether the keyboard has a Cmd key (a Mac, an iPad's), so a shortcut is named the Mac's way. */
const hasCmd = () => /Mac|iPhone|iPad|iPod/.test(navigator.platform)

/** The keys that send a message, as the keyboard names them; Cmd or Ctrl works on any. */
export const sendKeys = () => (hasCmd() ? '⌘↵' : 'Ctrl+Enter')
