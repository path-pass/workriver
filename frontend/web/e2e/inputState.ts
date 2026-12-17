import { writeFileSync } from 'node:fs'
import type { BrowserContext, Page, TestInfo } from '@playwright/test'

// Capture before the first teardown that could change the page. A test
// may use the context without the daemon or request them in either order.
const contexts = new WeakMap<TestInfo, BrowserContext>()

export async function watchInputs(context: BrowserContext, info: TestInfo) {
  await context.addInitScript(listen)
  contexts.set(info, context)
}

export async function attachInputs(info: TestInfo) {
  if (info.status !== 'failed' && info.status !== 'timedOut') return
  const context = contexts.get(info)
  if (!context) return
  contexts.delete(info)
  await Promise.all(context.pages().map(async (page, index) => {
    const state = await readInputs(page)
    const name = `input-state-${index + 1}`
    const path = info.outputPath(name + '.json')
    writeFileSync(path, JSON.stringify(state, null, 2))
    await info.attach(name, { path, contentType: 'application/json' })
  }))
}

// A stuck page must not hold up the daemon's stop. This limits only the diagnostic.
async function readInputs(page: Page) {
  const missing = { unavailable: 'no answer' }
  let giveUp!: () => void
  const unavailable = new Promise<void>(resolve => { giveUp = () => resolve() })
  page.once('crash', giveUp)
  page.once('close', giveUp)
  const timer = setTimeout(giveUp, 3000)
  try {
    return (await Promise.race([page.evaluate(() => window.inputState()), unavailable])) ?? missing
  } catch {
    return missing
  } finally {
    clearTimeout(timer)
    page.off('crash', giveUp)
    page.off('close', giveUp)
  }
}

// The trace samples the DOM on either side of a fill. Keep the events in
// between, with stable node numbers even if the same field mounts again.
declare global {
  interface Window {
    inputState(): unknown
  }
}

function listen() {
  const nodes = new WeakMap<Node, number>()
  let next = 0
  function describe(node: Node | null) {
    if (!node) return null
    if (!nodes.has(node)) nodes.set(node, ++next)
    const el = node instanceof Element ? node : node.parentElement
    return {
      node: nodes.get(node),
      tag: node.nodeName.toLowerCase(),
      role: el?.getAttribute('role') ?? null,
      name: el?.getAttribute('name') ?? null,
      id: el?.id || null,
      label: el?.getAttribute('aria-label') ?? null,
    }
  }
  const events: unknown[] = []
  for (const type of ['focus', 'blur', 'beforeinput', 'input']) {
    document.addEventListener(type, e => {
      if (!(e.target instanceof Node)) return
      events.push({ time: Date.now(), type, target: describe(e.target) })
      if (events.length > 20) events.shift()
    }, true)
  }
  window.inputState = () => {
    const s = document.getSelection()
    const fields = document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')
    return {
      time: Date.now(),
      active: describe(document.activeElement),
      hasFocus: document.hasFocus(),
      selection: s && {
        anchor: describe(s.anchorNode), anchorOffset: s.anchorOffset,
        focus: describe(s.focusNode), focusOffset: s.focusOffset,
        collapsed: s.isCollapsed, rangeCount: s.rangeCount,
      },
      fields: [...fields].filter(el => ['text', 'search', 'email', 'tel', 'url', 'textarea'].includes(el.type))
        .map(el => ({ ...describe(el), value: el.value, start: el.selectionStart, end: el.selectionEnd })),
      events,
    }
  }
}
