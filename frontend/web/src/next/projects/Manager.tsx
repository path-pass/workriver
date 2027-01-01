// A project's manager (page.md 6.1): its line by 5.3's table and its output, as for an agent of
// an intent (P5's parts). The manager is its role's one row, made with the project (data.md
// 6.1), running or closed: the project's read carries it. After a failed launch the line stays
// stopped with the reason, and "start again" (W6) is on it, until the user starts it
// (decision 76).
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import { Announced } from '../app/Announced'
import { useActed } from '../agents/acted'
import { AgentLine } from '../agents/AgentLine'
import { Output } from '../agents/output/Output'
import { FailedRead, Placeholder } from '../app/frames'
import { go } from '../app/route'
import { useAgents } from '../chat/agents'
import { useState } from 'react'

export function Manager({ project }: { project: string }) {
  const live = useLive(`manager:${project}`, ['projects', 'agents', 'deliveries'], () => calls.project(project).then(r => r.manager))
  const machines = useLive(live.data?.harness_error ? 'manager:machines' : null, ['projects'], () => calls.machines())
  const named = useAgents(project)
  const [waiting, setWaiting] = useState(false)
  const acted = useActed()
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const m = live.data
  const nameOf = (id: string) => named.byId?.get(id)?.name ?? id.slice(0, 8)
  const toMessage = (message: string) => go({ kind: 'project', project, view: 'manager', right: 'conversation', message })
  const about = { agent: m, machines: machines.data?.items, intentNo: 0, tasks: [], nameOf, acted: acted(m.id) }
  return (
    <Announced>
      <div className="flex min-h-0 flex-1 flex-col" data-manager="">
        <ul className="flex-none">
          <AgentLine {...about} picked={false} open onPick={() => {}} onWaiting={() => setWaiting(true)} />
        </ul>
        <section className="min-h-0 flex-1">
          <Output key={m.id} {...about} waiting={waiting} onWaiting={setWaiting} onMessage={toMessage} />
        </section>
      </div>
    </Announced>
  )
}
