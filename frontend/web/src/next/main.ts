// The new page's entry (docs/design/next/page.md 21.4). A1 gives it the sign-in exchange
// alone; P1 fills the rest.
import { browser, startSession } from './api/session'

void startSession(browser())
