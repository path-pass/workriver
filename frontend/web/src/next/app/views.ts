// The table of the page's views, one line a view (page.md 21.4): each slice that builds a view
// changes its line here and nothing else of app/. A view not built yet is drawn as its frame
// (frames.tsx `Later`), named by its slice.

/** Which slice builds each view of the middle and the right. */
export const VIEWS = {
  // Built: the flow (intents/Flow.tsx); its counts line is P2b's.
  'intent.flow': 'P3',
  'intent.code': 'P4',
  // Built: the agents and their output (agents/View.tsx).
  'intent.agents': 'P5',
  'project.merges': 'P7',
  'project.todos': 'P7',
  'project.manager': 'P7',
  machines: 'P7',
  // The channel's list is P2a's; the rest of the conversation (state lines, threads, the box) P2b's.
  conversation: 'P2a',
  needs: 'P6',
} as const

export type View = keyof typeof VIEWS
