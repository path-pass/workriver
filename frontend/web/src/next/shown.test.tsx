// Another's text is drawn through visible() (page.md 5.3, security.md "Shown as text"), held
// where it is drawn: inside the shared components most places draw through, then at each
// place that draws a name or a title itself. A right-to-left override (U+202E) in a name is
// drawn as its code point, never obeyed.
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { ChipName, Content } from '@/content/Chips'
import { visible } from '@/content/visible'
import { Who } from '@/agents/Mark'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Tip } from '@/ui/Tip'
import { Refused } from './api/client'
import type { Agent } from './api/wire'
import { details, FailedRead, RefusalLine } from './app/frames'
import { AgentName } from './chat/cards/Records'
import { RefsContext } from './chat/refs'
import { ActDialog, Choice } from './projects/forms'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const RLO = '‮'
const SHOWN = '⟨U+202E⟩'

let host: HTMLDivElement, root: Root
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  document.body.innerHTML = ''
})
const draw = async (node: React.ReactNode) => {
  await act(async () => root.render(<TooltipProvider delayDuration={0}>{node}</TooltipProvider>))
  await act(async () => {})
}
/** All the page shows now, portals included, with the override nowhere in it. */
const page = () => {
  const all = document.body.textContent!
  expect(all).not.toContain(RLO)
  return all
}

describe('the shared components draw a name visible', () => {
  it('Content', async () => {
    await draw(<Content text={`plan ${RLO}b`} />)
    expect(page()).toBe(`plan ${SHOWN}b`)
  })

  it('ChipName, short and shortened (what is shown, what is read out)', async () => {
    await draw(
      <>
        <ChipName name={`a${RLO}fdp.command`} />
        <ChipName name={`report-of-the-week-long-name${RLO}fdp.command`} />
      </>,
    )
    const [short, long] = [...host.querySelectorAll('.chip-name')]
    expect(short.textContent).toBe(`a${SHOWN}fdp.command`)
    expect(long.querySelector('.sr-only')!.textContent).toBe(`report-of-the-week-long-name${SHOWN}fdp.command`)
    expect(long.querySelector('[aria-hidden]')!.textContent).toContain('fdp.command')
    page()
  })

  it('Tip, given a string', async () => {
    await draw(
      <Tip text={`by ${RLO}worker`}>
        <button type="button">x</button>
      </Tip>,
    )
    await act(async () => host.querySelector('button')!.focus())
    expect(document.querySelector('[role="tooltip"]')!.textContent).toBe(`by ${SHOWN}worker`)
    page()
  })

  it("Who: an agent's mark, its initials: a mark of the name is whole, never its bracket alone", async () => {
    await draw(<><Who name={`${RLO}worker-3`} /><Who name={`${RLO}ab cd`} /></>)
    expect([...host.querySelectorAll('.who')].map(w => w.textContent)).toEqual([`${SHOWN}3`, `${SHOWN}C`])
    page()
  })

  it('ChipName: shortened in the middle, a mark at either end of the cut is whole or left out', async () => {
    const atHead = `${'a'.repeat(15)}${RLO}${'b'.repeat(20)}.md`
    const atTail = `${'a'.repeat(30)}${RLO}bbbb.md`
    await draw(<><ChipName name={atHead} /><ChipName name={atTail} /></>)
    const shown = [...host.querySelectorAll('.chip-name [aria-hidden]')].map(s => s.textContent)
    expect(shown).toEqual([`${'a'.repeat(15)}…bbbbbbb.md`, `${'a'.repeat(22)}…bbbb.md`])
    // The whole name, visible, is still read out.
    expect([...host.querySelectorAll('.chip-name .sr-only')].map(s => s.textContent)).toEqual([visible(atHead), visible(atTail)])
    page()
  })

  it("ActDialog's title and question, Choice's options", async () => {
    await draw(
      <ActDialog open onOpenChange={() => {}} title={`Remove ${RLO}repo`} ask={`Remove ${RLO}repo?`} submit="Remove" onSubmit={async () => {}}>
        <Choice label="Machine" value="m1" onChange={() => {}} options={[{ value: 'm1', label: `box ${RLO}one` }]} />
      </ActDialog>,
    )
    const all = page()
    expect(all).toContain(`Remove ${SHOWN}repo`)
    expect(all).toContain(`Remove ${SHOWN}repo?`)
    expect(all).toContain(`box ${SHOWN}one`)
  })

  it("AgentName: an agent by its name in a conversation (an approval card's head)", async () => {
    const agents = new Map([['a1', { id: 'a1', name: `worker-${RLO}3` } as Agent]])
    await draw(
      <RefsContext.Provider value={{ project: 'p', names: {}, agents }}>
        <AgentName id="a1" />
      </RefsContext.Provider>,
    )
    expect(page()).toBe(`worker-${SHOWN}3`)
  })
})

describe("a refusal's words and details", () => {
  const refused = new Refused(422, { kind: 'invalid', code: 'nobody.knows_this', params: { name: `x${RLO}y` }, message: `no ${RLO}such` })
  it('the service\'s sentence, drawn when the dictionaries have none for its code, in place and as a failed read', async () => {
    await draw(
      <>
        <RefusalLine error={refused} />
        <FailedRead error={refused} retry={() => {}} />
      </>,
    )
    expect(page().split(`no ${SHOWN}such`)).toHaveLength(3)
  })
  it('the details copied', () => {
    expect(details(refused)).not.toContain(RLO)
    expect(details(refused)).toContain(`"message":"no ${SHOWN}such"`)
    expect(details(refused)).toContain(`"name":"x${SHOWN}y"`)
  })
})

// The guard: no file of the page draws a name or a title as it came. Read from the source, one
// rule each for the three ways such a value is drawn: as a text child (`{x.name}`), as a
// tooltip, label or alt (`title={x.title}`), and inside a translated sentence (`t('k', {name:
// x.name})`). A value drawn through visible() is not one of them, nor one given to a shared
// component that draws it visible (`<Who name=…>`, `<ChipName name=…>`, `<ActDialog title=…>`).
// What it does not see: a name held in a variable of another name first (`{who}`, `{text}`);
// those places are held by the tests of their views.
const SRC = join(import.meta.dirname, '..')
const FILES = [join(SRC, 'next'), join(SRC, 'content/Chips.tsx'), join(SRC, 'ui/Tip.tsx'), join(SRC, 'agents/Mark.tsx')]
const PROP = String.raw`[\w$]+(?:\??\.[\w$]+)*\.(?:name|title)`
const RULES: [string, RegExp][] = [
  ['a text child', new RegExp(String.raw`(?<![=\w$])\{\s*(${PROP})\s*\}`, 'g')],
  ['a tooltip, label or alt', new RegExp(String.raw`\b(?:title|aria-label|alt)=\{\s*(${PROP})\s*\}`, 'g')],
  ['in a translated sentence', new RegExp(String.raw`\bt\(\s*['\`][^'\`]+['\`]\s*,\s*\{[^}]*?\b\w+:\s*(${PROP})\s*[,}]`, 'g')],
]
/** The shared components that draw these props visible themselves. */
const DRAWS_VISIBLE = new Set(['ActDialog'])
/** Names that are not another's text, by file: each with why. */
const NOT_ANOTHERS: Record<string, Record<string, string>> = {
  'next/app/GoTo.tsx': { 'i.name': 'an intent\'s page name, made of its number ("i14")' },
  'next/attention/Inbox.tsx': { 'g.name': "a gate's page name", 'a.task.name': "a task's page name", 's.name': "a task's page name", 'f.name': "a review's page name", 'd.title': 'drawn by its row, visible there' },
  'next/projects/PutOff.tsx': { 'i.name': "a review's page name", 'f.name': 'a finding\'s, made of its level and number ("P1-1")' },
  'next/chat/refs.tsx': { 'n.name': "a task's or an intent's page name (an agent's is drawn visible)" },
  'next/intents/Flow.tsx': { 'data.name': "a node's page name" },
  'next/chat/Composer.tsx': { 'o.name': 'a task\'s or an intent\'s page name in the "#" completion', 'stop.name': "the user's own file, too long a name to post", 'f.name': "the user's own file, not posted yet" },
}
const sources = (p: string): string[] =>
  p.endsWith('.tsx') ? [p] : readdirSync(p, { withFileTypes: true }).flatMap(e => (e.isDirectory() ? sources(join(p, e.name)) : e.name.endsWith('.tsx') && !e.name.includes('.test.') ? [join(p, e.name)] : []))

it('no file of the page draws a name or a title without visible()', () => {
  const found: string[] = []
  for (const file of FILES.flatMap(sources)) {
    const name = relative(SRC, file)
    const text = readFileSync(file, 'utf8')
    for (const [how, rule] of RULES)
      for (const m of text.matchAll(rule)) {
        const tag = [...text.slice(0, m.index).matchAll(/<([A-Za-z][\w.]*)/g)].at(-1)?.[1]
        if ((tag !== undefined && DRAWS_VISIBLE.has(tag)) || NOT_ANOTHERS[name]?.[m[1]] !== undefined) continue
        found.push(`${name}:${text.slice(0, m.index).split('\n').length} ${how}: ${m[1]}`)
      }
  }
  expect(found).toEqual([])
})
