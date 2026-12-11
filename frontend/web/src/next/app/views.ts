// The table of the page's views, one line a view (page.md 21.4): each slice that builds a view
// changes its line here and nothing else of app/. A view not built yet is drawn as its frame
// (frames.tsx `Later`), named by its slice.

/** Which slice builds each view of the middle and the right. */
export const VIEWS = {
  // Built: the flow (intents/Flow.tsx); its counts on the title line (app/Middle.tsx) P2b's.
  'intent.flow': 'P3',
  // Built: the code view (code/View.tsx).
  'intent.code': 'P4',
  // Built: the agents and their output (agents/View.tsx).
  'intent.agents': 'P5',
  // Built: the merges (projects/Merges.tsx).
  'project.merges': 'P7',
  // Built: the to-dos (projects/Todos.tsx).
  'project.todos': 'P7',
  // Built: the manager (projects/Manager.tsx).
  'project.manager': 'P7',
  // Built: the machines (machines/Machines.tsx).
  machines: 'P7',
  // Built: the channel's list (P2a), its messages, threads and box (P2b).
  conversation: 'P2b',
  // Built: what needs you (attention/Needs.tsx).
  needs: 'P6',
} as const

export type View = keyof typeof VIEWS
