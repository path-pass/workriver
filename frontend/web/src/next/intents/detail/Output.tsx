// An output of the intent, by its number (page.md 5.1a): a link with its title, and the window
// it opens, which reads it whole. A gate's answer comes there in its parts, each said whose it is.
import { useContext, useState, type ReactNode } from 'react'
import { OTHER } from '@/content/choice/surface'
import { visible } from '@/content/visible'
import { contentLang, useT } from '@/i18n'
import * as calls from '../../api/calls'
import type { GivenOutput, OutputOne, OutputVersion } from '../../api/wire'
import { FailedRead } from '../../app/frames'
import { Files, useRead } from '../../attachments/Files'
import { useFilesText } from '../../attachments/text'
import { Window } from '../../attachments/Viewer'
import { RefsContext } from '../../chat/refs'
import { gateResult, type Kinded } from '../kinds'
import { useIntentText } from '../text'
import { Prose } from './Prose'
import type { Task } from './types'

/** `label`: what the link says in place of the number and the title, which its window has. */
export function OutputLink({ o, label, gate }: { gate?: Kinded; o: Omit<OutputVersion, 'task' | 'base'>; label?: string }) {
  const { t } = useIntentText()
  const [open, setOpen] = useState(false)
  const title = o.gate ? t('output.answer', { no: o.task_no, title: visible(o.title) }) : visible(o.title)
  const name = `d${o.doc} v${o.version}`
  // A space of the code's font is wide: a narrow one between the number and the version.
  const shown = <><span className="font-mono [word-spacing:-0.3em]">{name}</span> <span lang={contentLang(title)}>{title}</span></>
  return (
    <>
      <button type="button" className="text-left text-sm underline underline-offset-2" onClick={e => (e.currentTarget.focus(), setOpen(true))} data-output={o.id}>
        {label ?? shown}
      </button>
      {open && <Window title={`${name} ${title}`} shown={shown} onClose={() => setOpen(false)}><Whole gate={gate} key={o.id} id={o.id} /></Window>}
    </>
  )
}

/** An output's link, and beside it one to the version it was made from. */
export function Numbered({ o }: { o: OutputVersion }) {
  const { t } = useIntentText()
  return (
    <div>
      <OutputLink o={o} />
      {o.base && <> · <OutputLink o={{ ...o, ...o.base }} label={t('output.base', { doc: o.doc, version: o.base.version })} /></>}
    </div>
  )
}

/** The versions the teamlead gave a task, each a link, and beside one its document's newest when that is another. */
export function Given({ list, title, none, byId }: { byId: (id: string) => Task | undefined; list: GivenOutput[]; title: string; none?: string }) {
  const { t } = useIntentText()
  if (list.length === 0) return none ? <p className="mt-2 text-xs text-ink-2" data-given="">{none}</p> : null
  return (
    <div className="mt-2" data-given="">
      <h4 className="text-xs text-ink-2">{title}</h4>
      {list.map(g => g.output && (
        <div key={g.id} className="mt-1">
          <OutputLink o={g.output} gate={byId(g.output.task)?.its} />
          {g.newer && <> · <OutputLink o={g.newer} gate={byId(g.newer.task)?.its} label={t('output.newer', { version: g.newer.version })} /></>}
        </div>
      ))}
    </div>
  )
}

function Whole({ id, gate }: { id: string; gate?: Kinded }) {
  const { t: files } = useFilesText()
  const lookup = useContext(RefsContext)!
  const { got, error, retry } = useRead(async () => {
    const output = await calls.outputWhole(id)
    // The intent's other tasks may still be loading when a given answer is opened.
    const kind = gate ?? (output.answer && output.output ? await calls.task(output.output.task) : undefined)
    return { ...output, kind }
  })
  if (error !== undefined) return <FailedRead error={error} retry={retry} />
  if (got === undefined) return <p className="text-sm text-ink-2">{files('loading')}</p>
  return (
    <RefsContext.Provider value={{ ...lookup, names: { ...lookup.names, ...got.names } }}>
      <div className="flex flex-col gap-3 p-1 text-sm wrap-anywhere" data-output-body="">
        {got.answer ? <Answered gate={got.kind} answer={got.answer} text={got.text} /> : got.text && <Prose text={got.text} fold={false} />}
        <Files list={got.files} />
      </div>
    </RefsContext.Provider>
  )
}

function Answered({ gate, answer: { result, picked, option }, text }: { gate?: Kinded; answer: NonNullable<OutputOne['answer']>; text?: string }) {
  const { t } = useIntentText()
  const { t: app } = useT()
  const part = (name: string, body: ReactNode) => <section><h3 className="text-xs text-ink-2">{name}</h3>{body}</section>
  return (
    <>
      {part(t('gate.result'), gateResult(t, gate, result))}
      {picked !== undefined && (picked === OTHER && option === undefined ? part(t('output.picked'), app('choice.other')) : part(t('output.option'), <span lang={contentLang(option ?? picked)}>{visible(option ?? picked)}</span>))}
      {text ? part(t('output.words'), <Prose text={text} fold={false} />) : <p className="text-ink-2">{t('output.noWords')}</p>}
    </>
  )
}
