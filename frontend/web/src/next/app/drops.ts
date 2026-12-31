// What is dragged over the page and let go where nothing takes it (page.md 3.5): the browser would
// load a file, a link or an address dragged as text, some browsers in the page's place, with what
// the user was writing there.

/**
 * Refuses, on every page of `on`, what nothing there takes: not what an element took for itself (a
 * row being ordered), nor a file over a form that takes files (`data-takes-files`), nor a text or a
 * link over a field the user can write in, where the system puts it.
 */
export function refuseDrops(on: Window) {
  // `dragenter` too: let go before the first `dragover`, WebKit gives the page no `drop` unless the
  // page took that, and loads what was let go.
  for (const type of ['dragenter', 'dragover', 'drop'] as const) on.addEventListener(type, refuse)
}

function refuse(e: DragEvent) {
  if (e.defaultPrevented || !e.dataTransfer) return
  const at = e.target instanceof Element ? e.target : null
  const file = e.dataTransfer.types.includes('Files')
  if (!file && at?.closest('input, textarea')?.matches(':read-write')) return
  e.preventDefault()
  if (!(file && at?.closest('[data-takes-files]'))) e.dataTransfer.dropEffect = 'none'
}
