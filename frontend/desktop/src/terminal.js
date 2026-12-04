// The terminal's pane (client.md 4). C1 only tries it as a second view of the window
// (decision 146); C2 builds it: xterm.js, the pty, the button and the handle.
import { pick, t } from './i18n.js'

document.getElementById('bar').textContent = t(pick(), 'terminal.bar')
