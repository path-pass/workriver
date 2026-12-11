// A machine's load (page.md 6.2, R20): CPU and memory over the hour the service keeps, two lines
// in one small inline SVG (adapted from the old page's day chart: a polyline needs no chart
// library), and the newest sample's numbers as text: CPU, memory, swap, each filesystem's free
// space. No threshold and no colour of level (the user, 2026-12-10). Why the last reading
// failed, when it did, in a quiet line.
import { visible } from '@/content/visible'
import type { Load as Read, Sample } from '../api/types'
import { useMachinesText } from './text'

const HOUR = 60 * 60 * 1000
const GiB = 1024 ** 3

/** Memory used, in percent of the whole. */
const memory = (s: Sample) => (s.mem_total > 0 ? (s.mem_used * 100) / s.mem_total : null)

/** Bytes in the largest unit under 1024 of it (steps of 1024, as memory is counted). */
export function bytes(b: number, lang: string): string {
  const f = (unit: string, v: number) => new Intl.NumberFormat(lang, { style: 'unit', unit, maximumFractionDigits: 1 }).format(v)
  return b >= 1024 * GiB ? f('terabyte', b / 1024 / GiB) : b >= GiB ? f('gigabyte', b / GiB) : b >= 1024 ** 2 ? f('megabyte', b / 1024 ** 2) : f('kilobyte', b / 1024)
}

/**
 * The SVG path of one metric over the hour before the newest sample: a gap of more than two
 * steps (the service did not read) breaks the line; a sample without a value (the first CPU)
 * too.
 */
export function path(samples: Sample[], value: (s: Sample) => number | null, step: number): string {
  const end = samples.at(-1)?.at ?? 0
  const x = (at: number) => ((at - (end - HOUR)) / HOUR) * 240
  const y = (v: number) => 31.5 - (Math.min(Math.max(v, 0), 100) / 100) * 31
  let d = ''
  let before = -Infinity
  for (const s of samples) {
    const v = value(s)
    if (v === null) {
      before = -Infinity
      continue
    }
    d += `${s.at - before > 2 * step * 1000 ? 'M' : 'L'}${x(s.at).toFixed(1)} ${y(v).toFixed(1)} `
    before = s.at
  }
  return d.trim()
}

export function Load({ load }: { load: Read }) {
  const { t, lang } = useMachinesText()
  const last = load.samples.at(-1)
  const pct = (v: number | null) => (v === null ? t('noValue') : t('percent', { value: Math.round(v) }))
  return (
    <div className="flex flex-col gap-1 text-xs">
      {load.samples.length === 0 ? (
        <p className="text-ink-2">{t('noSample')}</p>
      ) : (
        <div className="flex items-center gap-3">
          <svg className="h-8 w-[240px] flex-none" viewBox="0 0 240 32" preserveAspectRatio="none" role="img" aria-label={t('loadChart')} data-load-chart="">
            <path d={path(load.samples, s => s.cpu, load.step_seconds)} fill="none" stroke="var(--ink-2)" strokeWidth="1.2" vectorEffect="non-scaling-stroke" />
            <path d={path(load.samples, memory, load.step_seconds)} fill="none" stroke="var(--water)" strokeWidth="1.2" vectorEffect="non-scaling-stroke" />
          </svg>
          <span className="flex items-center gap-1 text-ink-2">
            <i className="inline-block h-0.5 w-3 bg-[var(--ink-2)]" />
            {t('cpu')}
            <i className="ml-2 inline-block h-0.5 w-3 bg-[var(--water)]" />
            {t('memory')}
          </span>
        </div>
      )}
      {last && (
        <dl className="flex flex-wrap gap-x-4 gap-y-0.5" data-load-now="">
          <div className="flex gap-1">
            <dt className="text-ink-2">{t('cpu')}</dt>
            <dd>{pct(last.cpu)}</dd>
          </div>
          <div className="flex gap-1">
            <dt className="text-ink-2">{t('memory')}</dt>
            <dd>{t('usedOf', { used: bytes(last.mem_used, lang), total: bytes(last.mem_total, lang) })}</dd>
          </div>
          {last.swap_total > 0 && (
            <div className="flex gap-1">
              <dt className="text-ink-2">{t('swap')}</dt>
              <dd>{t('usedOf', { used: bytes(last.swap_used, lang), total: bytes(last.swap_total, lang) })}</dd>
            </div>
          )}
          {last.disks.map(d => (
            <div key={d.path} className="flex gap-1" data-disk={d.path}>
              <dt className="font-mono text-ink-2">{visible(d.path)}</dt>
              <dd>{t('freeOf', { free: bytes(d.free, lang), total: bytes(d.total, lang) })}</dd>
            </div>
          ))}
        </dl>
      )}
      {load.error !== null && <p className="text-ink-2">{t('readFailed', { why: visible(load.error) })}</p>}
    </div>
  )
}
