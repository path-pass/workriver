// Brings a column into view for a link of the other that leads into it: the conversation unfolded,
// and, where one column is shown at a time (page.md 13), the one it leads to. App.tsx provides both.
import { createContext } from 'react'

export const ShowConversation = createContext<() => void>(() => {})
export const ShowWork = createContext<() => void>(() => {})
