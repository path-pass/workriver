// A project's merge requests (page.md 6.1, R9): read whole, grouped by intent in the intents'
// rank, and within an intent its open ones first, then as its team made them. Each: its
// repository, its line's branch, the candidate commit, the line's implementation and the
// reviews of that commit (each by its name, what it was started with and what it ran), the
// line's findings by state, its result. The user has no merge action here. Drawn whole as plain
// DOM (the manager's answer for P7: measured on `year` before anything else is added).
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import type { Intent, MergeRequest, Ran, Repository } from '../api/types'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder } from '../app/frames'
import { go } from '../app/route'
import { grouped, isOpen, outcome } from './grouping'
import { useProjectsText } from './text'

interface Read {
  requests: MergeRequest[]
  intents: Map<string, Intent>
  repositories: Map<string, Repository>
}

/**
 * The requests, with the intents they are of and the project's repositories, for their names.
 * The ended intents by their list; one under way by its own read, only those the requests name
 * (not the sidebar, which counts each intent's needs and is the slow read on `year`).
 */
async function read(project: string): Promise<Read> {
  const [requests, ended, p] = await Promise.all([calls.merges(project), calls.endedIntents(project), calls.project(project)])
  const intents = new Map(ended.map(i => [i.id, i]))
  const under = [...new Set(requests.map(r => r.intent))].filter(i => !intents.has(i))
  for (const parts of await Promise.all(under.map(i => calls.intent(i)))) intents.set(parts.intent.id, parts.intent)
  return { requests, intents, repositories: new Map((p.repositories ?? []).map(r => [r.id, r])) }
}

export function Merges({ project }: { project: string }) {
  const { t } = useProjectsText()
  const live = useLive(`merges:${project}`, ['merges', 'work', 'projects'], () => read(project))
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const d = live.data
  if (d.requests.length === 0) return <p className="px-6 py-8 text-sm text-ink-2">{t('merges.none')}</p>
  return (
    <div className="min-h-0 flex-1 overflow-y-auto" data-merges="">
      <div className="mx-auto flex max-w-[960px] flex-col gap-5 px-5 py-4">
        {grouped(d.requests).map(g => {
          const i = d.intents.get(g.intent)
          return (
            <section key={g.intent} data-merge-group={g.intent} aria-label={i ? `i${i.no} ${i.title}` : g.intent}>
              <h2 className="flex items-baseline gap-1.5 border-b border-line pb-1 text-sm">
                {i ? (
                  <button type="button" className="flex min-w-0 items-baseline gap-1.5 text-left hover:underline" onClick={() => go({ kind: 'intent', project, intent: i.id })}>
                    <span className="flex-none font-mono text-xs text-ink-2">i{i.no}</span>
                    <b className="min-w-0 truncate font-[650]" lang={contentLang(i.title)}>
                      {i.title}
                    </b>
                  </button>
                ) : (
                  <span className="font-mono text-xs text-ink-2">{g.intent.slice(0, 8)}</span>
                )}
                <span className="ml-auto flex-none text-xs text-ink-2">{t('merges.count', { count: g.requests.length })}</span>
              </h2>
              <ul className="flex flex-col">
                {g.requests.map(r => (
                  <Request key={r.id} request={r} project={project} intent={i} repository={d.repositories.get(r.repository)} />
                ))}
              </ul>
            </section>
          )
        })}
      </div>
    </div>
  )
}

function Request({ request: r, project, intent, repository }: { request: MergeRequest; project: string; intent: Intent | undefined; repository: Repository | undefined }) {
  const { t } = useProjectsText()
  const said = outcome(r)
  const f = r.shows.findings
  const findings = (['open', 'accepted', 'rejected', 'deferred'] as const).filter(k => f[k] > 0)
  return (
    <li className="flex flex-col gap-1 border-b border-line py-2.5 text-sm" data-merge={r.id} data-open={isOpen(r) ? '' : undefined}>
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
        <span className="font-mono text-xs">{repository?.name ?? r.repository.slice(0, 8)}</span>
        <span className="min-w-0 truncate font-mono text-xs">{r.branch}</span>
        <span className="font-mono text-xs text-ink-2" title={r.head_sha}>
          {r.head_sha.slice(0, 8)}
        </span>
        <span className={isOpen(r) ? 'ml-auto text-xs text-ink' : 'ml-auto text-xs text-ink-2'} data-outcome="">
          {said.key === 'merges.merged' ? t('merges.merged', { sha: said.values.sha!.slice(0, 8), how: t(`merges.how.${said.values.how}` as never) }) : t(said.key as never, said.values)}
        </span>
      </div>
      <Tasks label={t('merges.implementation')} none={t('merges.noImplementation')} ran={r.shows.implementations} project={project} intent={intent} />
      <Tasks label={t('merges.reviews')} none={t('merges.noReview')} ran={r.shows.reviews} project={project} intent={intent} />
      <div className="text-xs text-ink-2" data-findings="">
        {findings.length === 0 ? t('merges.noFindings') : findings.map(k => t(`merges.findings.${k}`, { count: f[k] })).join(' · ')}
        {f.unhandled > 0 && <span className="text-amber-ink"> · {t('merges.unhandled', { count: f.unhandled })}</span>}
      </div>
    </li>
  )
}

/** The line's tasks of one kind: each by its name, what it was started with, what it ran. */
function Tasks({ label, none, ran, project, intent }: { label: string; none: string; ran: Ran[]; project: string; intent: Intent | undefined }) {
  const { t } = useProjectsText()
  return (
    <div className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5 text-xs text-ink-2">
      <span>{label}</span>
      {ran.length === 0 ? (
        <span>{none}</span>
      ) : (
        ran.map(x => (
          <span key={x.task} className="inline-flex items-baseline gap-1" data-ran={x.task}>
            {intent ? (
              <button type="button" className="font-mono text-ink underline decoration-dotted underline-offset-[3px]" onClick={() => go({ kind: 'intent', project, intent: intent.id, task: x.task })}>
                i{intent.no}#{x.no}
              </button>
            ) : (
              <span className="font-mono">#{x.no}</span>
            )}
            <span>{x.asked ? (x.asked.model ? `${x.asked.harness} · ${x.asked.model}` : x.asked.harness) : t('merges.notAsked')}</span>
            <span>{x.ran_model ? t('merges.ran', { model: x.ran_model }) : t('merges.notReported')}</span>
          </span>
        ))
      )}
    </div>
  )
}
