// A task's thread head (page.md 7.1, 3.2): its name in one line, a link to its panel, where its
// facts are. A review's and a gate's thread still holds what they found and how they are
// answered, and so their facts: its name `i14#5`, kind, title, state, its line (its
// branch), its agent (a chip), its dependencies (chips), what it was started with and what the
// harness reported it ran ("not reported"), its evidence. No commit is shown beside a piece of
// evidence: no record holds one. A blind review's head names the worker made for it.
import { useContext, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import type { TaskDetail, TaskRow } from '../api/wire'
import { Chip, RefsContext } from './refs'
import { useChatText } from './text'

export function TaskHead({ intentNo, task, tasks }: { intentNo?: string; task: TaskDetail; tasks: TaskRow[] }) {
  const { t } = useChatText()
  const lookup = useContext(RefsContext)!
  const byId = new Map(tasks.map(x => [x.id, x]))
  const agent = task.agent === null ? undefined : lookup.agents?.get(task.agent)
  const row = (label: string, value: ReactNode, key: string) => (
    <div className="contents" data-head={key}>
      <dt className="text-ink-2">{label}</dt>
      <dd className="min-w-0">{value}</dd>
    </div>
  )
  if (task.kind === 'implement' || task.kind === 'research')
    return (
      <div className="flex-none border-b border-line px-4 py-2 text-sm" data-task-head={task.id}>
        <Chip id={task.id} n={{ kind: 'task', name: `${intentNo}#${task.no}`, title: task.title, project: lookup.project, intent: task.intent, earlier: false }} />
      </div>
    )
  return (
    <div className="flex-none border-b border-line px-4 py-3 text-xs" data-task-head={task.id}>
      <div className="mb-2 text-sm">
        <span className="font-mono">
          {intentNo}#{task.no}
        </span>{' '}
        <b className="font-[600]" lang={contentLang(task.title)}>
          {visible(task.title)}
        </b>
      </div>
      <dl className="grid grid-cols-[max-content_1fr] gap-x-3 gap-y-1">
        {row(t('head.kind'), t(`head.kinds.${task.kind}`), 'kind')}
        {row(t('head.state'), t(`head.states.${task.state}`), 'state')}
        {row(t('head.line'), task.line === null ? t('head.none') : <span className="font-mono">{task.line}</span>, 'line')}
        {row(
          t('head.agent'),
          task.agent === null ? (
            t('head.none')
          ) : (
            <>
              <Chip id={task.agent} n={agent ? { kind: 'agent', name: agent.name } : { kind: 'not_here' }} />
              {task.blind && <span className="text-ink-2"> {t('role.blind')}</span>}
            </>
          ),
          'agent',
        )}
        {task.after.length > 0 &&
          row(
            t('head.after'),
            <span className="flex flex-wrap gap-1">
              {task.after.map(id => {
                const d = byId.get(id)
                return <Chip key={id} id={id} n={d ? { kind: 'task', name: `${intentNo}#${d.no}`, title: d.title, project: lookup.project, intent: d.intent, earlier: false } : { kind: 'not_here' }} />
              })}
            </span>,
            'after',
          )}
        {task.asked !== null && row(t('head.asked'), visible([task.asked.harness, task.asked.model].filter(Boolean).join(' · ')), 'asked')}
        {task.asked !== null && row(t('head.ran'), (task.ran_model !== null ? visible(task.ran_model) : null) ?? <span className="text-ink-2">{t('head.notReported')}</span>, 'ran')}
        {task.evidence.length > 0 &&
          row(
            t('head.evidence'),
            <ul className="space-y-0.5">
              {task.evidence.map(e => (
                <li key={e.id}>
                  <code className="font-mono">{visible(e.command)}</code> <span className="text-ink-2">→</span> {visible(e.result)}
                </li>
              ))}
            </ul>,
            'evidence',
          )}
      </dl>
    </div>
  )
}
