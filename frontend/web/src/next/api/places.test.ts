import { describe, expect, it } from 'vitest'
import { concerns, parseNotice, touches, type Notice } from './places'

const p = 'p1'
const i = 'i1'

describe('notices and the places of views (page.md 21.2 item 2)', () => {
  it('a_view_reads_for_a_place_it_contains_or_lies_in', () => {
    // A task's change names its intent: the intent's views and the project's read.
    const task: Notice = { kinds: ['work'], places: [{ project: p, intent: i }] }
    expect(concerns(task, ['work'], { project: p, intent: i })).toBe(true)
    expect(concerns(task, ['work'], { project: p })).toBe(true)
    expect(concerns(task, ['work'], 'everything')).toBe(true)
    // A conversation inside the intent: the notice's place contains it.
    expect(concerns(task, ['work'], { project: p, intent: i, conversation: 'm1' })).toBe(true)
    // A new intent names its project: a project with no intent reads.
    expect(concerns({ kinds: ['work'], places: [{ project: p }] }, ['work'], { project: p, intent: 'i9' })).toBe(true)
    // "Everywhere" is always right.
    expect(concerns({ kinds: ['work'], places: 'everywhere' }, ['work'], { project: 'other' })).toBe(true)
  })

  it('a_notice_elsewhere_reads_nothing', () => {
    const task: Notice = { kinds: ['work'], places: [{ project: p, intent: i }] }
    // Another intent of the same project, another project.
    expect(concerns(task, ['work'], { project: p, intent: 'i2' })).toBe(false)
    expect(concerns(task, ['work'], { project: 'p2' })).toBe(false)
    // A kind the view does not read.
    expect(concerns(task, ['chat'], { project: p, intent: i })).toBe(false)
    // A manager, in the project and in none of its intents, is not inside an intent.
    const manager: Notice = { kinds: ['agents'], places: [{ project: p, agent: 'a1' }] }
    expect(concerns(manager, ['agents'], { project: p, intent: i })).toBe(false)
    expect(concerns(manager, ['agents'], { project: p })).toBe(true)
    // Two conversations of one intent are apart.
    expect(touches({ project: p, intent: i, conversation: 'm1' }, { project: p, intent: i, conversation: 'm2' })).toBe(false)
  })

  it('reads what the stream sends, and nothing that is not a notice', () => {
    expect(parseNotice('{"kinds":["work"],"places":"everywhere"}')).toEqual({ kinds: ['work'], places: 'everywhere' })
    expect(parseNotice('{"kinds":["chat"],"places":[{"project":"p","conversation":"m"}]}')).toEqual({ kinds: ['chat'], places: [{ project: 'p', conversation: 'm' }] })
    expect(parseNotice('nope')).toBeNull()
    expect(parseNotice('{"places":"everywhere"}')).toBeNull()
  })
})
