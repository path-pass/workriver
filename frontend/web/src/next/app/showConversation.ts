// Brings the right column into view for a link of the middle that leads into it: unfolded, and,
// where one column is shown at a time (page.md 13), in place of the work. App.tsx provides it.
import { createContext } from 'react'

export const ShowConversation = createContext<() => void>(() => {})
