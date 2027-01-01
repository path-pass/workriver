// The page's performance marks (perf.md 5): `performance.mark`, only with `?perf=1`, after the
// named content is drawn; the scripts under frontend/web/perf/ read them.
const on = typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('perf') === '1'

export function perfMark(name: string) {
  if (on) performance.mark(name)
}
