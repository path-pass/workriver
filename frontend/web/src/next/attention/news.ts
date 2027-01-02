// A new row of "needs you" sounds and shows a desktop notification while the page is open,
// each only while the user turned it on in settings (page.md 7.2, 18); the notification only when
// the user is elsewhere: none for a row that comes while the page's window is in front, then or
// later. The first answer is
// what was there when the page loaded: not news. A row is new by its key; one that only
// changes keeps it. A gate that waits again, a sign-in that expires again, a quota used up again or a machine cut off again is a new coming
// of its row (its `since`). The sound is shared by the open tabs (attention/sound.ts: one
// plays); a notification by its tag (one per row). A notification is the browser's default
// kind, never one that stays until clicked (an agent sets how many come), and it is closed
// when its row leaves.
import { useEffect, useRef } from 'react'
import { notify, notifyWanted } from '@/attention/notice'
import { rowPlayer, rowSound, soundWanted, useAllowSound, type Sounding } from '@/attention/sound'
import { visible, visibleStrict } from '@/content/visible'
import type { LiveRead } from '../api/useLive'
import { openMessage } from '../app/openMessage'
import { go } from '../app/route'
import { useCalled } from '../chat/text'
import { inFront } from '../lib/front'
import { inbox, LOG } from './select'
import { goToNeed, inConversation, type AllNeeds } from './shared'
import { useAttentionText } from './text'

/** A row as news: its key, its coming, and what its notification says and opens. */
interface News extends Sounding {
  title: string
  body: string
  open(): void
}

type T = ReturnType<typeof useAttentionText>['t']

/** `talk`: brings the conversation into view, for what is in it; `work`: the middle, for a page. */
export function newsOf(n: AllNeeds, t: T, called: ReturnType<typeof useCalled>, talk: () => void, work: () => void): News[] {
  // A card, on its page; when it cannot be read, "needs you", where its row is.
  const card = (id: string) => () => void openMessage(id, undefined, true).then(went => went && work(), () => (go({ kind: 'home', right: 'needs' }), talk()))
  return inbox(n).map((r): News => {
    const open = () => goToNeed(r)
    switch (r.kind) {
      case 'approval': {
        const a = r.approval
        return {
          key: r.key,
          once: r.key,
          title: t('notify.approval', { agent: visible(a.agent_name) }),
          body: visibleStrict(a.approval.summary),
          open: card(a.approval.card),
        }
      }
      case 'question': {
        const q = r.question
        return { key: r.key, once: r.key, title: t('asks', { agent: called(q.agent_name, q.role) }), body: visible(q.title), open: card(q.message) }
      }
      case 'rules':
        return { key: r.key, once: r.key, title: t(`rules.${r.rules.audience}`), body: visible(n.project_titles[r.rules.project] ?? r.rules.project), open: card(r.rules.message) }
      case 'stopped':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.stopped', { agent: visible(r.stopped.agent_name) }), body: `${r.stopped.name} ${visible(r.stopped.title)}`, open }
      case 'gate':
        return { key: r.key, once: `${r.key}@${r.gate.since}`, title: t('notify.gate'), body: `${r.gate.name} ${visible(r.gate.title)}`, open: () => (open(), work()) }
      case 'lead':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.lead'), body: `i${r.lead.no} ${visible(r.lead.title)}`, open }
      case 'manager':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.manager'), body: visible(n.project_titles[r.manager.project] ?? r.manager.project), open }
      case 'findings':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.findings'), body: `${r.findings.name} ${visible(r.findings.title)}`, open }
      case 'message':
        return { key: r.key, once: r.key, title: t('notify.message'), body: visible(r.message.text.split('\n')[0]!), open: () => (open(), inConversation(r) ? talk() : work()) }
      case 'cut_off':
        return { key: `cut_off:${r.machine.machine}`, once: r.key, title: t('notify.cutOff'), body: visible(r.machine.name), open }
      case 'sign_in':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.signIn'), body: visible(r.signIn.harness), open }
      case 'quota':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.quota'), body: visible(r.quota.harness), open }
      case 'failing':
        return { key: r.key, once: `${r.key}@${r.since}`, title: t('notify.failing'), body: `${t('failingLog')} ${LOG}`, open }
    }
  })
}

/** The sound and the notification for the shared read's new rows (App.tsx). */
export function useNeedsNews(read: LiveRead<AllNeeds>, showConversation: () => void, showWork: () => void) {
  const { t } = useAttentionText()
  const called = useCalled()
  // As the columns are when it is clicked, not when it came.
  const show = useRef({ showConversation, showWork })
  show.current = { showConversation, showWork }
  const play = useRef(rowPlayer())
  const shown = useRef(rowSound())
  // The notifications shown, by their row's key: each is closed when its row leaves.
  const open = useRef(new Map<string, Notification>())
  useEffect(() => {
    if (read.data === undefined) return
    const rows = newsOf(read.data, t, called, () => show.current.showConversation(), () => show.current.showWork())
    void play.current(rows, soundWanted())
    const fresh = new Set(shown.current(rows, notifyWanted() && !inFront()))
    const here = new Set(rows.map(r => r.key))
    for (const [key, n] of open.current)
      if (!here.has(key)) {
        n.close()
        open.current.delete(key)
      }
    for (const r of rows)
      if (fresh.has(r.once)) {
        // Not one that stays until clicked: an agent sets how many come (P6's review).
        const n = notify(r.title, r.body, r.key, { open: r.open, stay: false })
        if (n !== null) open.current.set(r.key, n)
      }
    // The language changing is no news: `t` is left out on purpose.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [read.data])
  useAllowSound()
}
