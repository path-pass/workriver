// A new row of "needs you" sounds and shows a desktop notification while the page is open,
// each only while the user turned it on in settings (page.md 7.2, 18). The first answer is
// what was there when the page loaded: not news. A row is new by its key; one that only
// changes keeps it. A gate that waits again, or a sign-in that expires again, is a new coming
// of its row (its `since`). The sound is shared by the open tabs (attention/sound.ts: one
// plays); a notification by its tag (one per row).
import { useEffect, useRef } from 'react'
import { notify, notifyWanted } from '@/attention/notice'
import { rowPlayer, rowSound, soundWanted, useAllowSound, type Sounding } from '@/attention/sound'
import { visible } from '@/content/visible'
import * as calls from '../api/calls'
import type { LiveRead } from '../api/useLive'
import { go } from '../app/route'
import { goTo, type AllNeeds } from './shared'
import { useAttentionText } from './text'

/** A row as news: its key, its coming, and what its notification says and opens. */
interface News extends Sounding {
  title: string
  body: string
  open(): void
}

type T = ReturnType<typeof useAttentionText>['t']

export function newsOf(n: AllNeeds, t: T): News[] {
  return [
    ...n.gates.map(g => ({
      key: `gate:${g.task}`,
      once: `gate:${g.task}@${g.since}`,
      title: t('notify.gate'),
      body: `${g.name} ${visible(g.title)}`,
      open: () => go({ kind: 'intent', project: g.project, intent: g.intent, task: g.task, message: g.card }),
    })),
    ...n.approvals.map(a => ({
      key: `approval:${a.approval.id}`,
      once: `approval:${a.approval.id}`,
      title: t('notify.approval', { agent: visible(a.agent_name) }),
      body: visible(a.approval.summary),
      open: () => void calls.message(a.approval.card).then(r => goTo(r.message)),
    })),
    ...n.messages.map(m => ({
      key: `message:${m.id}`,
      once: `message:${m.id}`,
      title: t('notify.message'),
      body: visible(m.text.split('\n')[0]!),
      open: () => goTo(m),
    })),
    ...n.sign_in.map(s => ({
      key: `sign_in:${s.machine}:${s.harness}`,
      once: `sign_in:${s.machine}:${s.harness}@${s.since_ms}`,
      title: t('notify.signIn'),
      body: s.harness,
      open: () => go({ kind: 'machines', machine: s.machine }),
    })),
  ]
}

/** The sound and the notification for the shared read's new rows (App.tsx). */
export function useNeedsNews(read: LiveRead<AllNeeds>) {
  const { t } = useAttentionText()
  const play = useRef(rowPlayer())
  const shown = useRef(rowSound())
  useEffect(() => {
    if (read.data === undefined) return
    const rows = newsOf(read.data, t)
    void play.current(rows, soundWanted())
    const fresh = new Set(shown.current(rows, notifyWanted()))
    for (const r of rows) if (fresh.has(r.once)) notify(r.title, r.body, r.key, r.open)
    // The language changing is no news: `t` is left out on purpose.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [read.data])
  useAllowSound()
}
