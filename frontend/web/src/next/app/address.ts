// The page's addresses (page.md 3.3) [one-way]: they name objects by id, so a link survives a
// supersede (the new intent has a new id) and names exactly what was looked at. Display
// numbers are only shown, never in an address.

export type IntentView = 'flow' | 'code' | 'agents'
/** A project's views, in their order on the switch and the keys 1 to 4. */
export const PROJECT_VIEWS = ['merges', 'todos', 'manager', 'schedules'] as const
export type ProjectView = (typeof PROJECT_VIEWS)[number]
export type Right = 'conversation' | 'needs'

/** What an address names. */
export type Address =
  | { kind: 'home'; right?: Right }
  | { kind: 'sign-in' }
  | {
      kind: 'project'
      project: string
      view?: ProjectView
      /** The schedule, or the suggestion of one, that the schedules were opened for. */
      schedule?: string
      thread?: string
      message?: string
      right?: Right
    }
  | {
      kind: 'intent'
      project: string
      intent: string
      view?: IntentView
      task?: string
      /** The finding of the picked review that is unfolded; with a task only. */
      finding?: string
      /** A commit: no task's, picked in the flow in place of a task; or, in the code view, one of `line`. */
      commit?: string
      /** The line the code view opens at. */
      line?: string
      agent?: string
      thread?: string
      message?: string
      /** A task is picked, and the conversation is the channel (or a `thread` of it) in place of the task's thread. Kept beside `right`: "needs you" in front does not lose it. */
      talk?: 'channel'
      right?: Right
    }
  | { kind: 'machines'; machine?: string; right?: Right }
  | { kind: 'unknown'; path: string }

const INTENT_VIEWS: readonly string[] = ['flow', 'code', 'agents']
/** An id as an address segment: what ids are made of, nothing that needs escaping. */
const ID = /^[A-Za-z0-9_-]{1,80}$/

function part(s: string | null): string | undefined {
  return s !== null && ID.test(s) ? s : undefined
}

/** The address of `pathname`, `search` and `hash`. */
export function parse(pathname: string, search = '', hash = ''): Address {
  const q = new URLSearchParams(search)
  const right: Right | undefined = q.get('right') === 'needs' ? 'needs' : undefined
  const message = hash.startsWith('#m-') ? part(hash.slice(3)) : undefined
  const seg = pathname.split('/').filter(Boolean)
  // "Needs you" is over every project: it is reached with nothing picked too.
  if (seg.length === 0) return clean({ kind: 'home', right })
  if (seg.length === 1 && seg[0] === 'sign-in') return { kind: 'sign-in' }
  if (seg[0] === 'machines' && seg.length <= 2) {
    const machine = seg[1] === undefined ? undefined : part(seg[1])
    if (seg.length === 2 && !machine) return { kind: 'unknown', path: pathname }
    return clean({ kind: 'machines', machine, right })
  }
  if (seg[0] === 'p' && seg.length >= 2 && part(seg[1])) {
    const project = seg[1]
    const thread = part(q.get('thread'))
    if (seg.length === 2) {
      const v = q.get('view')
      const view = PROJECT_VIEWS.find(x => x === v)
      return clean({ kind: 'project', project, view, schedule: view === 'schedules' ? part(q.get('schedule')) : undefined, thread, message, right })
    }
    if (seg.length === 4 && seg[2] === 'i' && part(seg[3])) {
      const v = q.get('view')
      const view = v !== null && INTENT_VIEWS.includes(v) ? (v as IntentView) : undefined
      const task = part(q.get('task'))
      return clean({ kind: 'intent', project, intent: seg[3], view, task, finding: task === undefined ? undefined : part(q.get('finding')), commit: task === undefined ? part(q.get('commit')) : undefined, line: view === 'code' ? part(q.get('line')) : undefined, agent: part(q.get('agent')), thread, message, talk: task !== undefined && q.get('talk') === 'channel' ? 'channel' : undefined, right })
    }
  }
  return { kind: 'unknown', path: pathname }
}

/** The address as a path, its query and its anchor. */
export function format(a: Address): string {
  const q = new URLSearchParams()
  let path: string
  switch (a.kind) {
    case 'home':
      path = '/'
      break
    case 'sign-in':
      return '/sign-in'
    case 'unknown':
      return a.path
    case 'machines':
      path = a.machine ? `/machines/${a.machine}` : '/machines'
      break
    case 'project':
      path = `/p/${a.project}`
      if (a.view) q.set('view', a.view)
      if (a.view === 'schedules' && a.schedule) q.set('schedule', a.schedule)
      if (a.thread) q.set('thread', a.thread)
      break
    case 'intent':
      path = `/p/${a.project}/i/${a.intent}`
      if (a.view) q.set('view', a.view)
      if (a.task) q.set('task', a.task)
      if (a.task && a.finding) q.set('finding', a.finding)
      if (a.view === 'code' && a.line) q.set('line', a.line)
      if (!a.task && a.commit) q.set('commit', a.commit)
      if (a.agent) q.set('agent', a.agent)
      if (a.thread) q.set('thread', a.thread)
      if (a.task && a.talk) q.set('talk', a.talk)
      break
  }
  if (a.right === 'needs') q.set('right', a.right)
  const s = q.toString()
  const anchor = 'message' in a && a.message ? `#m-${a.message}` : ''
  return `${path}${s ? `?${s}` : ''}${anchor}`
}

/** The project an address is in, if it is in one. */
export function projectOf(a: Address): string | undefined {
  return a.kind === 'project' || a.kind === 'intent' ? a.project : undefined
}

function clean<T extends object>(a: T): T {
  for (const k of Object.keys(a) as (keyof T)[]) if (a[k] === undefined) delete a[k]
  return a
}
