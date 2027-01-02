import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { parseSync, Visitor, type ESTree } from 'vite'
import { describe, expect, it, vi } from 'vitest'
import { ActDialog } from '../projects/forms'
import { ManagerLine } from '../projects/ManagerLine'
import * as calls from './calls'
import { Refused } from './client'
import { OneAtATime } from './act'
import type { Agent } from './wire'

const tick = () => new Promise(r => setTimeout(r, 0))

/** A project's manager the user closed: its line offers "start again" (W6). */
const closedManager: Agent = {
  id: 'm1', machine: 'here', project: 'example', intent: null, role: 'manager', name: 'manager', harness: 'claude', model: null, generation: 1, turn: 3,
  state: 'closed', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: 1, blind: null, start_again: true, situation: { row: 'closed', by: { kind: 'user' } },
}

describe('every action is one at a time and shows its refusal in place', () => {
  it('a second run while one is on its way sends nothing', async () => {
    const seen: string[] = []
    const one = new OneAtATime(() => seen.push('changed'))
    let release!: () => void
    let calls = 0
    const f = () => {
      calls += 1
      return new Promise<string>(ok => (release = () => ok('done')))
    }
    const first = one.run(f)
    const second = one.run(f)
    expect(calls).toBe(1)
    expect(one.busy).toBe(true)
    expect(await second).toBeNull()
    release()
    expect(await first).toEqual({ value: 'done' })
    expect(one.busy).toBe(false)
    expect(one.error).toBeNull()
  })

  it('a refusal is kept to show in place, and the next run clears it', async () => {
    const one = new OneAtATime(() => {})
    const refusal = new Error('fixture refusal')
    expect(await one.run(() => Promise.reject(refusal))).toBeNull()
    expect(one.error).toBe(refusal)
    expect(one.busy).toBe(false)
    let release!: () => void
    const next = one.run(() => new Promise<void>(ok => (release = ok)))
    await tick()
    expect(one.error).toBeNull()
    release()
    await next
  })

  it('each project and intent write is in a runner callback or an ActDialog submit callback', () => {
    const sources = import.meta.glob<string>(['../**/*.{ts,tsx}', '!../**/*.test.{ts,tsx}'], { query: '?raw', import: 'default', eager: true })
    const writes = new Set<string>()
    // Read and write functions live together. Only POSTs and signing out need the runner.
    for (const block of sources['./calls.ts'].split(/\n(?=export )/)) {
      const name = /^export const (\w+) =/.exec(block)?.[1]
      if (name && /http\(\)\.(post|signOut)\b/.test(block)) writes.add(name)
    }
    const seen = new Set<string>()
    const outside: string[] = []
    for (const [file, source] of Object.entries(sources)) {
      const namespaces = new Set<string>()
      const names = new Map<string, string>()
      const runners = new Set<string>()
      const classes: ESTree.Class[] = []
      const guarded: ESTree.ArrowFunctionExpression[] = []
      const { program, errors } = parseSync(file, source)
      expect(errors, file).toEqual([])
      for (const item of program.body) {
        if (item.type !== 'ImportDeclaration' || !item.source.value.endsWith('/calls')) continue
        for (const spec of item.specifiers) {
          if (spec.type === 'ImportNamespaceSpecifier') namespaces.add(spec.local.name)
          if (spec.type === 'ImportSpecifier' && spec.imported.type === 'Identifier') names.set(spec.local.name, spec.imported.name)
        }
      }
      new Visitor({
        VariableDeclarator({ id, init }) {
          if (id.type !== 'Identifier') return
          if (init?.type === 'CallExpression' && init.callee.type === 'Identifier' && init.callee.name === 'useAct') runners.add(id.name)
          // An agent's runner, held by the view of the list (agents/acted.ts).
          if (init?.type === 'MemberExpression' && init.property.type === 'Identifier' && init.property.name === 'acted') runners.add(id.name)
        },
        // One that is a runner itself and keeps what it writes (projects/rules.ts).
        ClassDeclaration(node) {
          if (node.superClass?.type === 'Identifier' && node.superClass.name === 'OneAtATime') classes.push(node)
        },
        JSXOpeningElement({ name, attributes }) {
          if (name.type !== 'JSXIdentifier' || name.name !== 'ActDialog') return
          for (const attr of attributes) {
            if (attr.type === 'JSXAttribute' && attr.name.type === 'JSXIdentifier' && attr.name.name === 'onSubmit'
              && attr.value?.type === 'JSXExpressionContainer' && attr.value.expression.type === 'ArrowFunctionExpression') guarded.push(attr.value.expression)
          }
        },
        CallExpression(node) {
          const { callee } = node
          let write: string | undefined
          if (callee.type === 'Identifier') write = names.get(callee.name)
          if (callee.type === 'MemberExpression' && callee.object.type === 'Identifier' && callee.property.type === 'Identifier') {
            if (namespaces.has(callee.object.name)) write = callee.property.name
            if (runners.has(callee.object.name) && callee.property.name === 'run' && node.arguments[0]?.type === 'ArrowFunctionExpression') guarded.push(node.arguments[0])
          }
          if (callee.type === 'MemberExpression' && callee.object.type === 'ThisExpression' && callee.property.type === 'Identifier' && callee.property.name === 'run'
            && classes.some(c => c.start <= node.start && node.end <= c.end) && node.arguments[0]?.type === 'ArrowFunctionExpression') guarded.push(node.arguments[0])
          if (write && writes.has(write)) {
            seen.add(write)
            if (!guarded.some(fn => fn.start <= node.start && node.end <= fn.end)) {
              outside.push(`${file}:${source.slice(0, node.start).split('\n').length} ${write}`)
            }
          }
        },
      }).visit(program)
    }
    expect(writes.size).toBeGreaterThan(0)
    expect(seen).toEqual(writes)
    expect(outside).toEqual([])
  })

  it('submitting an action dialog twice while pending invokes its write once', async () => {
    const root = createRoot(document.createElement('div'))
    let resolve!: () => void
    const pending = new Promise<void>(ok => { resolve = ok })
    const submit = vi.fn(() => pending)
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    try {
      await act(() => root.render(createElement(ActDialog, {
        open: true, title: 'Edit intent', submit: 'Save', onSubmit: submit, onOpenChange: () => {}, children: null,
      })))
      const form = document.querySelector('form')!
      act(() => {
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
        form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
      })
      expect(submit).toHaveBeenCalledTimes(1)
    } finally {
      await act(async () => resolve())
      act(() => root.unmount())
      vi.unstubAllGlobals()
    }
  })

  it('pressing start again twice sends one manager start and shows its refusal on the row', async () => {
    const host = document.createElement('div')
    const root = createRoot(host)
    let refuse!: (error: Error) => void
    const pending = new Promise<never>((_, reject) => { refuse = reject })
    const start = vi.spyOn(calls, 'startManagerAgain').mockReturnValue(pending)
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    try {
      await act(() => root.render(createElement(ManagerLine, { manager: closedManager, project: 'example' })))
      const button = host.querySelector('button')!
      act(() => {
        button.click()
        button.click()
      })
      expect(start).toHaveBeenCalledExactlyOnceWith('example')
      expect(button.disabled).toBe(true)
      await act(async () => refuse(new Refused(422, { kind: 'invalid', code: 'test.refused', params: {}, message: 'manager start refused' })))
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('manager start refused')
      expect(button.disabled).toBe(false)
    } finally {
      act(() => root.unmount())
      start.mockRestore()
      vi.unstubAllGlobals()
    }
  })
})
