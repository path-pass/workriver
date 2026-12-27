// The viewer of a message's files (page.md 7.1): the ones the page shows (pictures, text kinds)
// one at a time, with previous / next (← →) and "download". A picture is drawn in `<img>`
// (Files.tsx `Picture`); a text kind as text the page renders (Markdown through the shared
// renderer, which draws no HTML); nothing else is opened (bytes.ts).
import { useContext, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { ChevronLeft, ChevronRight, Download } from 'lucide-react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { isField } from '@/lib/isField'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { Dialog, DialogContent, DialogTitle } from '@/ui/primitives/dialog'
import { Tip } from '@/ui/Tip'
import { RefusalLine } from '../app/frames'
import { MarkdownView } from '../app/MarkdownView'
import { ShowWork } from '../app/showConversation'
import type { Attachment } from '../api/wire'
import { CAP, download, kindOf, text, type Kind } from './bytes'
import { Picture, size, useRead } from './Files'
import { useFilesText } from './text'

export function Viewer({ list, at, onAt, onClose }: { list: Attachment[]; at: number; onAt: (k: number) => void; onClose: () => void }) {
  const { t } = useFilesText()
  const a = list[at]!
  const kind = kindOf(a)!
  const [failed, setFailed] = useState<unknown>(undefined)
  const many = list.length > 1
  const go = (k: number) => onAt((k + list.length) % list.length)
  const onKeyDown = (e: KeyboardEvent) => {
    if (!many || isField(e.target) || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return
    if (e.key === 'ArrowLeft') {
      e.preventDefault()
      go(at - 1)
    }
    if (e.key === 'ArrowRight') {
      e.preventDefault()
      go(at + 1)
    }
  }
  const tool = (label: string, icon: ReactNode, onClick: () => void) => (
    <Tip text={label}>
      <Button variant="ghost" size="icon-sm" aria-label={label} onClick={onClick}>
        {icon}
      </Button>
    </Tip>
  )
  return (
    <Window
      title={visible(a.name)}
      onKeyDown={onKeyDown}
      onClose={onClose}
      tools={
        <>
          {many && (
            <>
              {tool(t('prev'), <ChevronLeft aria-hidden />, () => go(at - 1))}
              <span className="min-w-10 text-center text-xs text-ink-2 tabular-nums">{t('counter', { n: at + 1, count: list.length })}</span>
              {tool(t('next'), <ChevronRight aria-hidden />, () => go(at + 1))}
            </>
          )}
          {tool(t('download'), <Download aria-hidden />, () => {
            setFailed(undefined)
            download(a).catch(setFailed)
          })}
        </>
      }
      under={failed !== undefined && <RefusalLine error={failed} />}
    >
      {kind === 'image' ? <Whole key={a.id} a={a} /> : <TextBody key={a.id} a={a} kind={kind} />}
    </Window>
  )
}

/**
 * The window something is read in: its title (`shown`: as it is drawn, when it is no file's name),
 * what can be done with it, and its body, which scrolls. Closed, the focus is back where it was;
 * left by a chip in it, whose place is under it, it is not taken from there.
 */
export function Window({ title, shown, tools, under, onKeyDown, onClose, children }: { title: string; shown?: ReactNode; tools?: ReactNode; under?: ReactNode; onKeyDown?: (e: KeyboardEvent) => void; onClose: () => void; children: ReactNode }) {
  const { t } = useFilesText()
  const show = useContext(ShowWork)
  const from = useRef(document.activeElement as HTMLElement | null)
  return (
    <Dialog open onOpenChange={o => !o && onClose()}>
      <DialogContent
        closeLabel={t('close')}
        aria-describedby={undefined}
        onKeyDown={onKeyDown}
        onCloseAutoFocus={e => (e.preventDefault(), from.current?.focus())}
        className="inset-4 flex w-auto max-w-none translate-x-0 translate-y-0 flex-col gap-2 p-3 shadow-xl sm:max-w-none max-[860px]:inset-0 max-[860px]:rounded-none"
        data-viewer=""
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1 pr-8">
          <DialogTitle className={cn('min-w-0 flex-1 truncate text-sm', !shown && 'font-mono')} title={title} lang={contentLang(title)}>
            {shown ?? title}
          </DialogTitle>
          {tools}
        </div>
        {under}
        <div tabIndex={0} aria-label={title} className="min-h-0 flex-1 overflow-auto overscroll-contain rounded-md outline-none focus-visible:ring-2 focus-visible:ring-you">
          <ShowWork.Provider value={() => (from.current = null, onClose(), show())}>{children}</ShowWork.Provider>
        </div>
      </DialogContent>
    </Dialog>
  )
}

/** A picture whole, in the viewer's box. */
function Whole({ a }: { a: Attachment }) {
  const { t } = useFilesText()
  return (
    <Picture a={a} alt={visible(a.name)} className="h-full w-full object-contain" waiting={<p className="text-sm text-ink-2">{t('loading')}</p>} failed={retry => <Failed a={a} retry={retry} />}>
      {img => img}
    </Picture>
  )
}

function TextBody({ a, kind }: { a: Attachment; kind: Exclude<Kind, 'image'> }) {
  const { t, lang } = useFilesText()
  const cap = CAP[kind]
  const r = useRead(() => text(a, cap))
  const loading = <p className="text-sm text-ink-2">{t('loading')}</p>
  if (r.error !== undefined) return <Failed a={a} retry={r.retry} />
  if (r.got === undefined) return loading
  const cut = r.got.size > cap
  const body = r.got.text
  return (
    <div className="p-1" data-text-kind={kind}>
      {cut && <p className="mb-3 text-xs text-ink-2">{t('cut', { shown: size(cap, lang), size: size(r.got.size, lang) })}</p>}
      {kind === 'markdown' ? (
        <MarkdownView text={body} webLinks loading={loading} />
      ) : (
        <pre className="viewer-text" lang={contentLang(body)}>
          {visible(body)}
        </pre>
      )}
    </div>
  )
}

function Failed({ a, retry }: { a: Attachment; retry: () => void }) {
  const { t } = useFilesText()
  return (
    <Button variant="outline" size="xs" onClick={retry} data-failed="">
      {t('failed', { name: visible(a.name) })}
    </Button>
  )
}
