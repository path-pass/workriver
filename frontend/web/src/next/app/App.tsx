// The page put together (page.md 3): the address, the three columns, the keys, go to and the
// connection's strip. Which project the left column shows follows the address, but going back to
// the projects (level one) keeps the middle as it is.
import { useEffect, useRef, useState } from 'react'
import { Column } from '../projects/Column'
import { answerOf, PROJECT_VIEWS, projectOf, type Address } from './address'
import { Columns, useWidth, type Folds } from './Columns'
import { ConnectionStrip } from './Connection'
import { GoTo } from './GoTo'
import { Middle, intentView } from './Middle'
import { Right, type Conversation } from './Right'
import { SharedAgents, useAgentsRead } from '../chat/agents'
import { AnswersContext, useAnswers } from '../intents/detail/answers'
import { HeldAnswers } from '../intents/detail/Held'
import { DecisionsContext, useDecisions } from '../intents/detail/decisions'
import { GateDraftsContext } from '../intents/detail/drafts'
import { RulesHome } from '../projects/RulesWindow'
import { needsOverAll, SharedProjects, useProjectsRead } from '../projects/shared'
import { ShowConversation, ShowWork } from './showConversation'
import { SharedNeeds, useNeedsRead } from '../attention/shared'
import { useNeedsNews } from '../attention/news'
import { OrderContext, useOrder } from './order'
import { go, goToView, useAddress } from './route'
import { ofInputMethod } from '@/lib/keys'
import { remember } from '@/lib/storage'
import { kept, record } from './kept'
import { plainKey } from '../lib/keys'

const FOLDS = 'workriver.next.folds'

/** The folds this browser kept; a damaged or misshapen value is none: the defaults. */
function readFolds(part: Folds['part']): Folds {
  const f = kept(FOLDS, record) ?? {}
  return { left: f.left === true, right: f.right === true, over: false, part }
}

/** The conversation the right column shows for an address: the intent's, else the project's. */
function conversationOf(a: Address): Conversation | null {
  if (a.kind === 'intent') return { project: a.project, intent: a.intent }
  if (a.kind === 'project') return { project: a.project }
  return null
}

/**
 * The conversation the right column shows: the address's; on the machines (which name no
 * project), the one it had, so picking "machines" leaves the right column as it was (page.md 3.1).
 */
function useConversation(a: Address): Conversation | null {
  const [last, setLast] = useState<Conversation | null>(() => conversationOf(a))
  const now = conversationOf(a)
  const key = now ? `${now.project}/${now.intent ?? ''}` : null
  useEffect(() => {
    if (now) setLast(now)
    else if (a.kind !== 'machines') setLast(null)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, a.kind])
  return a.kind === 'machines' ? last : now
}

export function App() {
  const address = useAddress()
  const width = useWidth()
  const conversation = useConversation(address)
  // The agents the conversation names, read once for every view of it (chat/agents.ts).
  const agents = useAgentsRead(conversation)
  // The open projects with their numbers, read once for the left column and the narrow bar (projects/shared.ts).
  const projects = useProjectsRead()
  // What waits for the user, read once for "needs you", its sound and its notification (attention/shared.ts).
  const needs = useNeedsRead()
  // What the user writes for a gate, and an answer in the seconds it can be taken back (intents/detail/answers.ts).
  const answers = useAnswers()
  const decisions = useDecisions()
  const order = useOrder(needs.data, answers, answerOf(address))
  // Narrow, the conversation is shown first (page.md 13), but for an address of one thing's page.
  const [folds, setFoldsState] = useState<Folds>(() => readFolds(answerOf(address) === undefined ? 'conversation' : 'work'))
  const setFolds = (f: Folds) => {
    setFoldsState(f)
    remember(FOLDS, JSON.stringify({ left: f.left, right: f.right }))
  }
  // The gate whose form is on the screen: its panel's, or its page's.
  const form = address.kind === 'intent' && (width !== 'narrow' || folds.part === 'work') && ['flow', 'answer'].includes(intentView(address)) ? address.task : undefined
  const showConversation = () => setFolds({ ...folds, right: false, part: 'conversation' })
  const showWork = () => setFolds({ ...folds, part: 'work' })
  useNeedsNews(needs, showConversation, showWork)
  // The left column's level: the address's project, until the user goes back to level one.
  const [level, setLevel] = useState<string | null>(projectOf(address) ?? null)
  const addressProject = projectOf(address) ?? null
  useEffect(() => {
    if (addressProject !== null) setLevel(addressProject)
  }, [addressProject])
  const [goTo, setGoTo] = useState(false)
  const picked = address.kind === 'intent' ? address.intent : null
  // Medium, the column open over the middle closes when the address changes.
  const where = `${address.kind}:${projectOf(address) ?? ''}:${picked ?? ''}`
  useEffect(() => {
    if (folds.over) setFolds({ ...folds, over: false })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [where])
  // Narrow, picking an intent on the projects shows its work.
  useEffect(() => {
    if (picked !== null && width === 'narrow' && folds.part === 'projects') setFolds({ ...folds, part: 'work' })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picked])

  // Outside the effect, which is made again at every drawing: one between G and the next key loses nothing.
  const pending = useRef<string | null>(null)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (ofInputMethod(e)) return
      const mod = e.metaKey || e.ctrlKey
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setGoTo(true)
        return
      }
      if (mod && e.key.toLowerCase() === 'b') {
        e.preventDefault()
        // Medium, the left column is a strip: the key opens it over the middle and folds it.
        if (width === 'medium') setFolds({ ...folds, over: !folds.over })
        else setFolds({ ...folds, left: !folds.left })
        return
      }
      if (mod && e.key === '\\') {
        e.preventDefault()
        setFolds({ ...folds, right: !folds.right })
        return
      }
      if (!plainKey(e)) return
      // G then M / C / N: machines, conversation (of an answer's page its Talk), needs you.
      if (pending.current === 'g') {
        pending.current = null
        const k = e.key.toLowerCase()
        if (k === 'm') go({ kind: 'machines' })
        else if (k === 'n' && address.kind !== 'unknown' && address.kind !== 'sign-in') go({ ...address, right: 'needs' })
        else if (k === 'c' && answerOf(address) !== undefined) {
          // It leads to the field, and is not typed in it.
          e.preventDefault()
          document.querySelector<HTMLElement>('[data-talk] [data-box]')?.focus()
        }
        else if (k === 'c' && 'right' in address && address.right === 'needs') go({ ...address, right: undefined })
        return
      }
      if (e.key.toLowerCase() === 'g') {
        pending.current = 'g'
        return
      }
      // 1 / 2 / 3 / 4: the middle's choices.
      const n = ['1', '2', '3', '4'].indexOf(e.key)
      if (n < 0) return
      if (address.kind === 'intent') {
        const v = (['flow', 'code', 'agents'] as const)[n]
        if (v !== undefined && v !== intentView(address)) goToView({ kind: 'intent', project: address.project, intent: address.intent, view: v })
      } else if (address.kind === 'project') {
        go({ ...address, view: PROJECT_VIEWS[n], schedule: undefined })
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const left = (
    <Column
      level={level}
      setLevel={setLevel}
      address={address}
      fold={width === 'wide' ? () => setFolds({ ...folds, left: true, over: false }) : undefined}
      goTo={() => setGoTo(true)}
    />
  )
  return (
    <div className="next-page flex h-dvh flex-col bg-canvas text-ink">
      <AnswersContext.Provider value={answers}>
        <GateDraftsContext.Provider value={answers.drafts}>
          <DecisionsContext.Provider value={decisions}>
            <SharedProjects.Provider value={projects}>
              <SharedNeeds.Provider value={needs}>
                <OrderContext.Provider value={order}>
                  <SharedAgents.Provider value={conversation && { ...conversation, agents }}>
                    <ShowConversation.Provider value={showConversation}>
                      <ShowWork.Provider value={showWork}>
                        <RulesHome>
                          <Columns width={width} folds={folds} setFolds={setFolds} left={left} middle={<Middle address={address} />} right={<Right address={address} conversation={conversation} />} needs={needsOverAll(projects)} />
                        </RulesHome>
                      </ShowWork.Provider>
                    </ShowConversation.Provider>
                  </SharedAgents.Provider>
                </OrderContext.Provider>
              </SharedNeeds.Provider>
            </SharedProjects.Provider>
            <ConnectionStrip older={projects.data?.older}><HeldAnswers open={form} /></ConnectionStrip>
          </DecisionsContext.Provider>
        </GateDraftsContext.Provider>
      </AnswersContext.Provider>
      <GoTo open={goTo} onOpenChange={setGoTo} />
    </div>
  )
}
