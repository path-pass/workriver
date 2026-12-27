// An output of the intent, by its number (page.md 5.1a): a link with its title, and the window
// it opens, which reads it whole. A gate's answer comes there in its parts, each said whose it is.
import { useContext, useState, type ReactNode } from 'react'
import { OTHER } from '@/content/choice/surface'
import { visible } from '@/content/visible'
import { contentLang, useT } from '@/i18n'
import * as calls from '../../api/calls'
import type { OutputOne, OutputVersion } from '../../api/wire'
import { FailedRead } from '../../app/frames'
import { ShowWork } from '../../app/showConversation'
import { Files, useRead } from '../../attachments/Files'
import { useFilesText } from '../../attachments/text'
import { Window } from '../../attachments/Viewer'
import { RefsContext } from '../../chat/refs'
import { useIntentText } from '../text'
import { Prose } from './Prose'

export function OutputLink({ o }: { o: OutputVersion }) {
  const { t } = useIntentText()
  const [open, setOpen] = useState(false)
  const show = useContext(ShowWork)
  const close = () => setOpen(false)
  const title = o.gate ? t('output.answer', { no: o.task_no, title: visible(o.title) }) : visible(o.title)
  const name = `d${o.doc} v${o.version}`
  return (
    <>
      <button type="button" className="text-left text-sm underline underline-offset-2" onClick={() => setOpen(true)} data-output={o.id}>
        <span className="font-mono">{name}</span> <span lang={contentLang(title)}>{title}</span>
      </button>
      {open && (
        <Window title={`${name} ${title}`} onClose={close}>
          {/* What a chip in it leads to is under the window. */}
          <ShowWork.Provider value={() => (close(), show())}><Whole key={o.id} id={o.id} /></ShowWork.Provider>
        </Window>
      )}
    </>
  )
}

function Whole({ id }: { id: string }) {
  const { t: files } = useFilesText()
  const lookup = useContext(RefsContext)!
  const { got, error, retry } = useRead(() => calls.outputWhole(id))
  if (error !== undefined) return <FailedRead error={error} retry={retry} />
  if (got === undefined) return <p className="text-sm text-ink-2">{files('loading')}</p>
  return (
    <RefsContext.Provider value={{ ...lookup, names: { ...lookup.names, ...got.names } }}>
      <div className="flex flex-col gap-3 p-1 text-sm wrap-anywhere" data-output-body="">
        {got.answer ? <Answered answer={got.answer} text={got.text} /> : got.text && <Prose text={got.text} fold={false} />}
        <Files list={got.files} />
      </div>
    </RefsContext.Provider>
  )
}

function Answered({ answer: { result, picked, option }, text }: { answer: NonNullable<OutputOne['answer']>; text?: string }) {
  const { t } = useIntentText()
  const { t: app } = useT()
  const part = (name: string, body: ReactNode) => <section><h3 className="text-xs text-ink-2">{name}</h3>{body}</section>
  return (
    <>
      {part(t('gate.result'), t(`gate.${result}`))}
      {picked !== undefined && (picked === OTHER && option === undefined ? part(t('output.picked'), app('choice.other')) : part(t('output.option'), <span lang={contentLang(option ?? picked)}>{visible(option ?? picked)}</span>))}
      {text ? part(t('output.words'), <Prose text={text} fold={false} />) : <p className="text-ink-2">{t('output.noWords')}</p>}
    </>
  )
}
