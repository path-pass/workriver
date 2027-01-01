// A message's files (page.md 7.1 "its attachments"), in the order posted: pictures as small
// pictures, other files as chips with their size. A click on one the page shows (a picture, a
// text kind) opens the viewer over all of those; any other file downloads (bytes.ts).
import { useEffect, useState, type ReactNode } from 'react'
import { Download, FileText, X } from 'lucide-react'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { ChipName } from '@/content/Chips'
import { RefusalLine } from '../app/frames'
import type { Attachment } from '../api/wire'
import { download, kindOf, picture } from './bytes'
import { useFilesText } from './text'
import { Viewer } from './Viewer'

/** With `onRemove` (files still being put in a form), each has a ×; `fixed`: none can be taken out now, and each × leaves its room. */
export function Files({ list, onRemove, fixed = false }: { list: Attachment[]; onRemove?: (a: Attachment) => void; fixed?: boolean }) {
  const [open, setOpen] = useState<number | null>(null)
  const [failed, setFailed] = useState<unknown>(undefined)
  if (list.length === 0) return null
  const shown = list.filter(a => kindOf(a) !== null)
  const pictures = list.filter(a => kindOf(a) === 'image')
  const files = list.filter(a => kindOf(a) !== 'image')
  const remove = (a: Attachment) => onRemove && (() => onRemove(a))
  const save = (a: Attachment) => {
    setFailed(undefined)
    download(a).catch(setFailed)
  }
  return (
    // Safari gives a pressed button no focus; the viewer gives it back to what had it.
    <div data-files="" onClickCapture={e => (e.target as Element).closest('button')?.focus()}>
      {files.length > 0 && (
        <div className="mt-1 flex flex-wrap gap-1">
          {files.map(a => (
            <FileChip key={a.id} a={a} onClick={() => (kindOf(a) === null ? save(a) : setOpen(shown.indexOf(a)))} onRemove={remove(a)} fixed={fixed} />
          ))}
        </div>
      )}
      {pictures.length > 0 && (
        <div className="thumbs">
          {pictures.map(a => (
            <Thumb key={a.id} a={a} onClick={() => setOpen(shown.indexOf(a))} onRemove={remove(a)} fixed={fixed} />
          ))}
        </div>
      )}
      {failed !== undefined && <RefusalLine error={failed} />}
      {open !== null && <Viewer list={shown} at={open} onAt={setOpen} onClose={() => setOpen(null)} />}
    </div>
  )
}

function FileChip({ a, onClick, onRemove, fixed }: { a: Attachment; onClick: () => void; onRemove?: () => void; fixed: boolean }) {
  const { t, lang } = useFilesText()
  const shows = kindOf(a) !== null
  const Mark = shows ? FileText : Download
  const chip = (
    <button type="button" className="ctx hover:text-ink" onClick={onClick} aria-label={t(shows ? 'open' : 'downloadName', { name: visible(a.name) })} data-file={a.id}>
      <Mark aria-hidden className="size-3" />
      <ChipName name={a.name} />
      <span className="text-ink-2">{size(a.size, lang)}</span>
    </button>
  )
  return onRemove ? <span className="inline-flex items-center gap-0.5">{chip}<Remove a={a} onClick={onRemove} fixed={fixed} className="text-ink-2 hover:text-ink" /></span> : chip
}

function Remove({ a, onClick, fixed, className }: { a: Attachment; onClick: () => void; fixed: boolean; className: string }) {
  const { t } = useFilesText()
  return <button type="button" className={cn(className, fixed && 'invisible')} disabled={fixed} aria-label={t('remove', { name: visible(a.name) })} onClick={onClick}><X aria-hidden className="size-3" /></button>
}

/** A picture, small. */
function Thumb({ a, onClick, onRemove, fixed }: { a: Attachment; onClick: () => void; onRemove?: () => void; fixed: boolean }) {
  const { t } = useFilesText()
  return (
    <Picture
      a={a}
      alt=""
      waiting={<span className="thumb"><span className="block size-14 rounded-md bg-sunken" /></span>}
      failed={retry => (
        <span className="inline-flex items-center gap-0.5">
          <button type="button" className="ctx text-del" onClick={retry} data-file={a.id} data-failed="">
            {t('failed', { name: visible(a.name) })}
          </button>
          {onRemove && <Remove a={a} onClick={onRemove} fixed={fixed} className="text-ink-2 hover:text-ink" />}
        </span>
      )}
    >
      {img => (
        <span className="thumb">
          <button type="button" aria-label={t('open', { name: visible(a.name) })} onClick={onClick} data-file={a.id}>
            {img}
          </button>
          {onRemove && <Remove a={a} onClick={onRemove} fixed={fixed} className="x" />}
        </span>
      )}
    </Picture>
  )
}

/**
 * A picture in `<img>`, its bytes read when it is drawn. Its URL is let go as soon as the image
 * has loaded or failed (the picture stays drawn): a URL of the stored type that lived on could be
 * opened by the browser itself ("open image in a new tab") as a document of the page's origin,
 * an SVG's script with the user's session. One that never loaded is let go when it is not drawn.
 */
export function Picture({ a, alt, className, waiting, failed, children }: { a: Attachment; alt: string; className?: string; waiting: ReactNode; failed: (retry: () => void) => ReactNode; children: (img: ReactNode) => ReactNode }) {
  const r = useRead(() => picture(a), url => URL.revokeObjectURL(url))
  if (r.error !== undefined) return failed(r.retry)
  if (r.got === undefined) return waiting
  const done = () => URL.revokeObjectURL(r.got!)
  return children(<img src={r.got} alt={alt} className={className} onLoad={done} onError={done} />)
}

/** Reads once, again on "try again"; what it read, or why it could not. */
export function useRead<T>(read: () => Promise<T>, done?: (got: T) => void): { got?: T; error?: unknown; retry: () => void } {
  const [state, setState] = useState<{ got?: T; error?: unknown }>({})
  const [tries, setTries] = useState(0)
  useEffect(() => {
    let gone = false
    let got: T | undefined
    read().then(
      g => (gone ? done?.(g) : setState({ got: (got = g) })),
      error => !gone && setState({ error }),
    )
    return () => {
      gone = true
      if (got !== undefined) done?.(got)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- read once per mount and per try
  }, [tries])
  return { ...state, retry: () => (setState({}), setTries(n => n + 1)) }
}

/** A file's size in the reader's language: KB under a megabyte, then MB. */
export function size(bytes: number, lang: string): string {
  const mb = bytes >= 1024 ** 2
  return new Intl.NumberFormat(lang, { style: 'unit', unit: mb ? 'megabyte' : 'kilobyte', maximumFractionDigits: 1 }).format(bytes / (mb ? 1024 ** 2 : 1024))
}
