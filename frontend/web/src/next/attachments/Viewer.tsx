// The viewer of a message's files (page.md 7.1): the ones the page shows (pictures, text kinds)
// one at a time, with previous / next (← →), a picture whole or at full width, and "download".
// A picture is drawn in `<img>`; a text kind as text the page renders (Markdown through the
// shared renderer, which draws no HTML; JSON indented); nothing else is opened (bytes.ts).
import { lazy, Suspense, useEffect, useState, type KeyboardEvent, type ReactNode } from 'react'
import { ChevronLeft, ChevronRight, Download, ZoomIn, ZoomOut } from 'lucide-react'
import { contentLang } from '@/i18n'
import { isField } from '@/lib/isField'
import { Button } from '@/ui/primitives/button'
import { Dialog, DialogContent, DialogTitle } from '@/ui/primitives/dialog'
import { Tip } from '@/ui/Tip'
import { RefusalLine } from '../app/frames'
import type { Attachment } from '../api/types'
import { CAP, download, kindOf, picture, text, type Kind } from './bytes'
import { size, useRead } from './Files'
import { useFilesText } from './text'

const MarkdownView = lazy(() => import('@/content/Markdown'))

export function Viewer({ list, at, onAt, onClose }: { list: Attachment[]; at: number; onAt: (k: number) => void; onClose: () => void }) {
  const { t } = useFilesText()
  const a = list[at]!
  const kind = kindOf(a)!
  const [wide, setWide] = useState(false)
  const [failed, setFailed] = useState<unknown>(undefined)
  useEffect(() => setWide(false), [a.id])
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
  const tool = (label: string, icon: ReactNode, onClick: () => void, pressed?: boolean) => (
    <Tip text={label}>
      <Button variant="ghost" size="icon-sm" aria-label={label} aria-pressed={pressed} onClick={onClick}>
        {icon}
      </Button>
    </Tip>
  )
  return (
    <Dialog open onOpenChange={o => !o && onClose()}>
      <DialogContent
        closeLabel={t('close')}
        aria-describedby={undefined}
        onKeyDown={onKeyDown}
        className="inset-4 flex w-auto max-w-none translate-x-0 translate-y-0 flex-col gap-2 p-3 shadow-xl sm:max-w-none max-[860px]:inset-0 max-[860px]:rounded-none"
        data-viewer=""
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1 pr-8">
          <DialogTitle className="min-w-0 flex-1 truncate font-mono text-sm" title={a.name} lang={contentLang(a.name)}>
            {a.name}
          </DialogTitle>
          {many && (
            <>
              {tool(t('prev'), <ChevronLeft aria-hidden />, () => go(at - 1))}
              <span className="min-w-10 text-center text-xs text-ink-2 tabular-nums">{t('counter', { n: at + 1, count: list.length })}</span>
              {tool(t('next'), <ChevronRight aria-hidden />, () => go(at + 1))}
            </>
          )}
          {kind === 'image' && tool(t(wide ? 'zoomOut' : 'zoomIn'), wide ? <ZoomOut aria-hidden /> : <ZoomIn aria-hidden />, () => setWide(w => !w), wide)}
          {tool(t('download'), <Download aria-hidden />, () => {
            setFailed(undefined)
            download(a).catch(setFailed)
          })}
        </div>
        {failed !== undefined && <RefusalLine error={failed} />}
        <div tabIndex={0} aria-label={a.name} className="min-h-0 flex-1 overflow-auto overscroll-contain rounded-md outline-none focus-visible:ring-2 focus-visible:ring-you">
          {kind === 'image' ? <Picture key={a.id} a={a} wide={wide} onClick={() => setWide(w => !w)} /> : <TextBody key={a.id} a={a} kind={kind} />}
        </div>
      </DialogContent>
    </Dialog>
  )
}

function Picture({ a, wide, onClick }: { a: Attachment; wide: boolean; onClick: () => void }) {
  const { t } = useFilesText()
  const r = useRead(() => picture(a), url => URL.revokeObjectURL(url))
  if (r.error !== undefined) return <Failed a={a} retry={r.retry} />
  if (r.got === undefined) return <p className="text-sm text-ink-2">{t('loading')}</p>
  return <img src={r.got} alt={a.name} onClick={onClick} className={wide ? 'h-auto w-full max-w-none cursor-zoom-out' : 'h-full w-full cursor-zoom-in object-contain'} />
}

function TextBody({ a, kind }: { a: Attachment; kind: Exclude<Kind, 'image'> }) {
  const { t, lang } = useFilesText()
  const cap = CAP[kind]
  const r = useRead(() => text(a, cap))
  const loading = <p className="text-sm text-ink-2">{t('loading')}</p>
  if (r.error !== undefined) return <Failed a={a} retry={r.retry} />
  if (r.got === undefined) return loading
  const cut = r.got.size > cap
  let body = r.got.text
  // Whole JSON reads better indented; JSON that does not parse is shown as it is.
  if (kind === 'text' && !cut && /json$/i.test(a.mime + a.name)) {
    try {
      body = JSON.stringify(JSON.parse(body), null, 2)
    } catch {
      // as it is
    }
  }
  return (
    <div className="p-1" data-text-kind={kind}>
      {cut && <p className="mb-3 text-xs text-ink-2">{t('cut', { shown: size(cap, lang), size: size(r.got.size, lang) })}</p>}
      {kind === 'markdown' ? (
        <Suspense fallback={loading}>
          <MarkdownView text={body} />
        </Suspense>
      ) : (
        <pre className="viewer-text" lang={contentLang(body)}>
          {body}
        </pre>
      )}
    </div>
  )
}

function Failed({ a, retry }: { a: Attachment; retry: () => void }) {
  const { t } = useFilesText()
  return (
    <Button variant="outline" size="xs" onClick={retry} data-failed="">
      {t('failed', { name: a.name })}
    </Button>
  )
}
