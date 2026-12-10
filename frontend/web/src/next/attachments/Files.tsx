// A message's files (page.md 7.1 "its attachments"), in the order posted: pictures as small
// pictures, other files as chips with their size. A click on one the page shows (a picture, a
// text kind) opens the viewer over all of those; any other file downloads (bytes.ts).
import { useEffect, useState } from 'react'
import { Download, FileText } from 'lucide-react'
import { ChipName } from '@/content/Chips'
import { RefusalLine } from '../app/frames'
import type { Attachment } from '../api/types'
import { download, kindOf, picture } from './bytes'
import { useFilesText } from './text'
import { Viewer } from './Viewer'

export function Files({ list }: { list: Attachment[] }) {
  const [open, setOpen] = useState<number | null>(null)
  const [failed, setFailed] = useState<unknown>(undefined)
  if (list.length === 0) return null
  const shown = list.filter(a => kindOf(a) !== null)
  const pictures = list.filter(a => kindOf(a) === 'image')
  const files = list.filter(a => kindOf(a) !== 'image')
  const save = (a: Attachment) => {
    setFailed(undefined)
    download(a).catch(setFailed)
  }
  return (
    <div data-files="">
      {files.length > 0 && (
        <div className="mt-1 flex flex-wrap gap-1">
          {files.map(a => (
            <FileChip key={a.id} a={a} onClick={() => (kindOf(a) === null ? save(a) : setOpen(shown.indexOf(a)))} />
          ))}
        </div>
      )}
      {pictures.length > 0 && (
        <div className="thumbs">
          {pictures.map(a => (
            <Thumb key={a.id} a={a} onClick={() => setOpen(shown.indexOf(a))} />
          ))}
        </div>
      )}
      {failed !== undefined && <RefusalLine error={failed} />}
      {open !== null && <Viewer list={shown} at={open} onAt={setOpen} onClose={() => setOpen(null)} />}
    </div>
  )
}

function FileChip({ a, onClick }: { a: Attachment; onClick: () => void }) {
  const { t, lang } = useFilesText()
  const shows = kindOf(a) !== null
  const Mark = shows ? FileText : Download
  return (
    <button type="button" className="ctx hover:text-ink" onClick={onClick} aria-label={t(shows ? 'open' : 'downloadName', { name: a.name })} data-file={a.id}>
      <Mark aria-hidden className="size-3" />
      <ChipName name={a.name} />
      <span className="text-ink-2">{size(a.size, lang)}</span>
    </button>
  )
}

/** A picture, small; its bytes read when it is drawn, its URL let go when it is not. */
function Thumb({ a, onClick }: { a: Attachment; onClick: () => void }) {
  const { t } = useFilesText()
  const r = useRead(() => picture(a), url => URL.revokeObjectURL(url))
  if (r.error !== undefined)
    return (
      <button type="button" className="ctx text-del" onClick={r.retry} data-file={a.id} data-failed="">
        {t('failed', { name: a.name })}
      </button>
    )
  return (
    <span className="thumb">
      <button type="button" aria-label={t('open', { name: a.name })} onClick={onClick} data-file={a.id}>
        {r.got === undefined ? <span className="block size-14 rounded-md bg-sunken" /> : <img src={r.got} alt="" />}
      </button>
    </span>
  )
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
