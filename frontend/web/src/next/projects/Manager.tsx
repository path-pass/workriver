// A project's manager (page.md 6.1): its line by 5.3's table and its output, as for an agent of
// an intent (P5's parts). The manager is one row of the project, live or closed (a role's row,
// data.md 6.1): the live list first; when it is not there, the closed list (the manager's
// answer for P7). After a failed launch the line stays stopped with the reason, and "start
// again" (W6) is on it, until the user starts it (decision 76).
import * as calls from '../api/calls'
import type { Agent } from '../api/types'
import { useLive } from '../api/useLive'
import { AgentLine } from '../agents/AgentLine'
import { Output } from '../agents/output/Output'
import { useAct } from '../api/act'
import { Button } from '@/ui/primitives/button'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { go } from '../app/route'
import { useAgents } from '../chat/agents'
import { useState } from 'react'
import { useProjectsText } from './text'

const isManager = (a: Agent) => a.role === 'manager' && a.intent === null

/** The project's manager: live, else closed; none when the project has no such row. */
async function managerOf(project: string): Promise<Agent | null> {
  const live = (await calls.liveAgents(project)).find(isManager)
  if (live) return live
  return (await calls.closedAgents(project)).find(isManager) ?? null
}

export function Manager({ project }: { project: string }) {
  const live = useLive(`manager:${project}`, ['agents', 'deliveries'], () => managerOf(project))
  const named = useAgents(project)
  const [waiting, setWaiting] = useState(false)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const m = live.data
  if (m === null) return <NoManager project={project} />
  const nameOf = (id: string) => named.byId?.get(id)?.name ?? id.slice(0, 8)
  const toMessage = (message: string) => go({ kind: 'project', project, view: 'manager', right: 'conversation', message })
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-manager="">
      <ul className="flex-none">
        <AgentLine agent={m} team={undefined} intentNo={0} tasks={[]} nameOf={nameOf} picked={false} onPick={() => {}} onWaiting={() => setWaiting(true)} onMessage={toMessage} />
      </ul>
      <section className="min-h-0 flex-1">
        <Output key={m.id} agent={m} tasks={[]} intentNo={0} nameOf={nameOf} waiting={waiting} onWaiting={setWaiting} onMessage={toMessage} />
      </section>
    </div>
  )
}

/** No manager row at all: "no manager" and W6, which starts one. */
function NoManager({ project }: { project: string }) {
  const { t } = useProjectsText()
  const w = useAct()
  return (
    <div className="flex flex-col items-start gap-2 px-6 py-8 text-sm" data-manager="none">
      <p className="text-ink-2">{t('agent.none')}</p>
      <Button size="xs" variant="outline" disabled={w.busy} onClick={() => void w.run(() => calls.startManagerAgain(project))} data-act="startAgain">
        {t('w6.submit')}
      </Button>
      {w.error !== null && <RefusalLine error={w.error} />}
    </div>
  )
}
