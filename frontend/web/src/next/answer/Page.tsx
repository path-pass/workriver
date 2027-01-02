// The frame of a page of one thing (page.md 5.4): over its title the way back, before it what it is, in a
// word of ours; then its Input and its Output, halves of one height where the middle has the room,
// else one under the other with the Output at the foot. What is in the blocks is handed to it.
import { useCallback, useContext, useEffect, useId, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { Icon } from '@/ui/Icon'
import type { Intent, Project } from '../api/wire'
import { OrderContext } from '../app/order'
import { useLedHere } from '../projects/Suggestion'
import { useProjects } from '../projects/shared'
import { Next } from './Next'
import { useAnswerText } from './text'

/** What every page has: what it is of, and where that is. */
export interface Frame {
  /** What the page is of: whatever leads to it again puts the keyboard on its title again. */
  of: string
  project: Project
  intent?: Intent
  /** Its page's name, `i25#24`; an intent's own, `i25`, for a message of its channel. */
  name?: string
  back: () => void
  /** What is said of it, under it. */
  talk: (waits: boolean) => ReactNode
}

export function Page({ of, project, intent, name = intent && `i${intent.no}`, back, talk, icon, kind, title, input, output, children }: Frame & {
  icon: string
  kind: string
  title: ReactNode
  /** `beside`: after the block's name. */
  input?: { beside: ReactNode; body: ReactNode }
  /** `yours`: it waits for the user. */
  output?: { beside?: ReactNode; body: ReactNode; yours: boolean }
  children?: ReactNode
}) {
  const { t } = useAnswerText()
  const head = useLedHere<HTMLHeadingElement>(of, true)
  const { mark } = useContext(OrderContext)!
  const answered = output?.yours === false
  useEffect(() => mark(of, answered), [mark, of, answered])
  const several = (useProjects().data?.items.length ?? 0) > 1
  return (
    <div className="@container/page flex min-h-0 flex-1 flex-col">
      <div className="min-h-0 flex-1 overflow-y-auto @min-[560px]/page:scroll-pb-12" data-answer-page={of}>
        <div className="mx-auto flex max-w-[1120px] flex-col gap-3 px-5 pt-3 pb-5">
          <div>
            <button type="button" className="block max-w-full truncate text-xs text-ink-2 underline underline-offset-[3px] hover:text-ink" onClick={back} data-back-to="">
              {(several || !intent) && <span lang={contentLang(project.title)}>{visible(project.title)} </span>}
              {name && <span className="font-mono">{name} </span>}
              {intent && <span lang={contentLang(intent.title)}>{visible(intent.title)}</span>}
            </button>
            <h1 ref={head} tabIndex={-1} className="text-lg font-[650] wrap-anywhere whitespace-pre-wrap outline-none">
              <span className="mr-2 text-sm font-normal text-ink-2"><Icon name={icon} className="mr-1.5 inline size-4 align-[-3px]" />{kind}<span className="sr-only">: </span></span>
              {title}
              <span className="sr-only">, {[visible(project.title), name].filter(Boolean).join(', ')}</span>
            </h1>
          </div>
          {input && output && (
            <div className="flex flex-col gap-3 text-sm @min-[560px]/page:grid @min-[560px]/page:grid-cols-2">
              {/* Narrow, the Output covers the foot: what the keyboard goes to here stops above it. */}
              <Block name={t('input')} beside={input.beside} className="**:scroll-mb-[52dvh] @min-[560px]/page:**:scroll-mb-0">{input.body}</Block>
              <Block name={t('output')} beside={output.beside} yours={output.yours} className="sticky bottom-0 z-10 max-h-[50dvh] scroll-pb-12 overflow-y-auto @min-[560px]/page:static @min-[560px]/page:max-h-none @min-[560px]/page:overflow-visible"><Keeps>{output.body}<Next className="sticky bottom-0 z-10 -mx-3 bg-surface px-3 pt-2" /></Keeps></Block>
            </div>
          )}
          {children}
          {talk(output?.yours === true)}
        </div>
      </div>
    </div>
  )
}

export function Block({ name, beside, yours = false, className, children }: { name: string; beside?: ReactNode; yours?: boolean; className?: string; children: ReactNode }) {
  const id = useId()
  return (
    <section aria-labelledby={id} className={cn('min-w-0 rounded-md border bg-surface p-3 wrap-anywhere', yours ? 'border-you' : 'border-line', className)}>
      <div className="mb-1.5 flex min-w-0 items-baseline gap-2 text-xs text-ink-2">
        <h2 id={id} className="flex-none font-semibold text-ink">{name}</h2>
        {beside}
      </div>
      {children}
    </section>
  )
}

/** As high as it has been, at its width: what comes in the place of a form moves nothing. */
export function Keeps({ children }: { children: ReactNode }) {
  const box = useCallback((el: HTMLDivElement | null) => {
    if (!el) return
    let width = 0, most = 0
    const watch = new ResizeObserver(() => {
      if (el.offsetWidth !== width) {
        el.style.minHeight = ''
        ;[width, most] = [el.offsetWidth, 0]
      }
      most = Math.max(most, el.offsetHeight)
      el.style.minHeight = `${most}px`
    })
    watch.observe(el)
    return () => watch.disconnect()
  }, [])
  return <div ref={box} className="flex flex-col">{children}</div>
}
