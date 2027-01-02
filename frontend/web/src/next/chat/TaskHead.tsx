// A task's thread head (page.md 7.1, 3.2): its name in one line, a link to its panel, where its
// facts are, and how a gate is answered.
import { useContext } from 'react'
import type { TaskDetail } from '../api/wire'
import { Chip, RefsContext } from './refs'

export function TaskHead({ intentNo, task }: { intentNo?: string; task: Pick<TaskDetail, 'id' | 'no' | 'title' | 'intent'> }) {
  const lookup = useContext(RefsContext)!
  return (
    <div className="flex-none border-b border-line px-4 py-2 text-sm" data-task-head={task.id}>
      <Chip whole id={task.id} n={{ kind: 'task', name: `${intentNo}#${task.no}`, title: task.title, project: lookup.project, intent: task.intent, earlier: false }} />
    </div>
  )
}
