// A project's rules over the page (page.md 4): one read of them for the cards and the
// window, one window, opened from the left column's menu or a card, and what is written, with its
// save, kept here while the page is open.
import { useCallback, useMemo, useRef, useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/ui/primitives/dialog'
import * as calls from '../api/calls'
import { useLive, type LiveRead } from '../api/useLive'
import type { Audience, ProjectRules } from '../api/wire'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { useOpening, useOpenMessage } from '../app/openMessage'
import { useAgents } from '../chat/agents'
import { RulesContext, useWritings, type Writing } from './rules'
import { RulesTabs } from './RulesTabs'
import { useProjects } from './shared'
import { useProjectsText } from './text'

export function RulesHome({ children }: { children: ReactNode }) {
  const [at, setAt] = useState<{ project: string; audience?: Audience } | null>(null)
  const [asked, setAsked] = useState<readonly string[]>([])
  const writing = useWritings()
  const project = at?.project ?? asked.at(-1) ?? null
  const live = useLive(project && `rules:${project}`, ['projects'], () => calls.rules(project!))
  const open = useCallback((p: string, audience?: Audience) => setAt({ project: p, audience }), [])
  const ask = useCallback((p: string) => {
    setAsked(a => [...a, p])
    return () => setAsked(a => a.toSpliced(a.indexOf(p), 1))
  }, [])
  const place = useMemo(() => ({ open, ask, project, rules: live.data }), [open, ask, project, live.data])
  return (
    <RulesContext.Provider value={place}>
      {children}
      {at && <RulesWindow {...at} live={live} writing={writing} close={() => setAt(null)} />}
    </RulesContext.Provider>
  )
}

function RulesWindow({ project, audience, live, writing, close }: { project: string; audience?: Audience; live: LiveRead<ProjectRules>; writing: (project: string, audience: Audience) => Writing; close: () => void }) {
  const { t } = useProjectsText()
  const title = useProjects().data?.items.find(p => p.id === project)?.title
  const agents = useAgents(project)
  const open = useOpenMessage()
  // Closed to go to a message, the keyboard is not taken back from there.
  const left = useRef(false)
  const message = useOpening(async id => {
    await open(id)
    left.current = true
    close()
  })
  return (
    <Dialog open onOpenChange={o => !o && close()}>
      <DialogContent closeLabel={t('form.close')} aria-describedby={undefined} onCloseAutoFocus={e => left.current && e.preventDefault()} className="top-[7.5vh] flex max-h-[85vh] translate-y-0 flex-col sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>{title === undefined ? t('rules.menu') : t('rules.title', { project: visible(title) })}</DialogTitle>
        </DialogHeader>
        {message.refused !== null && <RefusalLine error={message.refused} />}
        {live.data ? (
          <RulesTabs
            project={project}
            rules={live.data}
            at={audience}
            writing={writing}
            who={id => agents.byId?.get(id)?.name}
            onMessage={message.open}
          />
        ) : live.error !== undefined ? (
          <FailedRead error={live.error} retry={live.retry} />
        ) : (
          <Placeholder />
        )}
      </DialogContent>
    </Dialog>
  )
}
