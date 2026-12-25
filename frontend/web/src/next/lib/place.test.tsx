// The end of an agent's output held by `usePlace`, on a scroller whose sizes and place the test sets:
// what the list library is told, when, and that telling it takes nobody for the reader.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { usePlace, type Place } from './place'

const VIEW = 100
let root: Root
let scroller: HTMLElement
let place: { current: Place }
let measured: (total: number) => void
/** The scroller's whole height, its place, and what the browser rounds a place to. */
let whole: number
let top: number
let grain: number
/** The browser delivers a change of size to the hook's observer. */
let resize: () => void
/** The place at each scroll event sent, by the page or by the test for the browser. */
let heard: number[]

function Holder() {
  measured = usePlace(scroller, place)
  return null
}

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('ResizeObserver', class {
    constructor(seen: () => void) {
      resize = seen
    }
    observe() {}
    disconnect() {}
  })
  whole = 300
  top = 200
  grain = 1
  heard = []
  place = { current: { at: 'bottom' } }
  scroller = document.createElement('div')
  Object.defineProperties(scroller, {
    clientHeight: { get: () => VIEW },
    scrollHeight: { get: () => whole },
    scrollTop: { get: () => top, set: (v: number) => (top = Math.floor(Math.max(0, Math.min(v, whole - VIEW)) / grain) * grain) },
  })
  scroller.addEventListener('scroll', () => heard.push(top))
  root = createRoot(document.createElement('div'))
  act(() => root.render(<Holder />))
})
afterEach(() => {
  act(() => root.unmount())
  vi.unstubAllGlobals()
})

/** The browser's own scroll event, a frame after a move. */
const native = () => scroller.dispatchEvent(new Event('scroll'))
/** The rows get taller, and the library reports the height it has measured of them. */
function grow(to: number, reported = to) {
  whole = to
  measured(reported)
}

describe('an output held at its end', () => {
  it('tells the list its new place in the step that moves the view', () => {
    grow(400)
    expect(top).toBe(300)
    expect(heard).toEqual([300])
  })

  it('changes nothing at the browser\'s own event after it', () => {
    grow(400)
    native()
    expect(heard).toEqual([300, 300])
    expect([top, place.current.at]).toEqual([300, 'bottom'])
    grow(450)
    expect([top, place.current.at]).toEqual([350, 'bottom'])
  })

  it('sends nothing when the write moves nothing', () => {
    // Not at the end by more than a pixel, and the browser rounds the way there back to where it is.
    grain = 8
    whole = 306
    measured(306)
    expect(top).toBe(200)
    expect(heard).toEqual([])
  })

  it('follows on with the pointer held still, when the list measures more in answer to being told', () => {
    scroller.dispatchEvent(new Event('pointerdown'))
    // Told of its place, the list measures the rows it now draws: twice as tall each time.
    const more = [450, 500]
    scroller.addEventListener('scroll', () => {
      const next = more.shift()
      if (next !== undefined) measured(next)
    })
    grow(500, 400)
    expect(heard).toEqual([300, 350, 400])
    expect([top, place.current.at]).toEqual([400, 'bottom'])
    native()
    grow(600)
    window.dispatchEvent(new Event('pointerup'))
    native()
    expect([top, place.current.at]).toEqual([500, 'bottom'])
  })

  it('leaves a reader who turned the wheel up where they are, when a late measurement comes before the event of their move', () => {
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }))
    top = 140
    grow(400)
    expect([top, place.current.at, heard]).toEqual([140, null, []])
    native()
    grow(450)
    expect([top, place.current.at]).toEqual([140, null])
  })

  it('lets a reader go who moves up right after it told the list, before the browser\'s event', () => {
    grow(400)
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }))
    top = 240
    native()
    grow(450)
    expect([top, place.current.at]).toEqual([240, null])
  })

  it('lets a reader go whose wheel was turned before it told the list, and whose move comes after', () => {
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }))
    grow(400)
    top = 240
    native()
    grow(450)
    expect([top, place.current.at]).toEqual([240, null])
  })

  it('still takes its first event for its own after a second one was sent inside it', () => {
    // The list hears an event before the hook, as on the page: it answers the first with a new
    // height, the hook moves the view and tells it again, and only then sees the first.
    scroller.addEventListener('scroll', () => measured(500), { capture: true, once: true })
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }))
    grow(500, 400)
    expect(heard).toEqual([400, 400])
    // The wheel's own move comes after both: the reader is let go, not pulled back.
    top = 340
    native()
    expect([top, place.current.at]).toEqual([340, null])
  })

  // Told there, the list would draw anew and change the size observed inside the delivery of sizes:
  // the browser then reports "ResizeObserver loop completed with undelivered notifications".
  it('moves the view and sends nothing while the browser delivers sizes', () => {
    // The height was reported before the rows' new padding reached the page.
    grow(300, 400)
    whole = 400
    resize()
    expect([top, heard]).toEqual([300, []])
    // The browser's event tells the list: nothing is left to tell at its next report.
    native()
    measured(400)
    expect([top, place.current.at, heard]).toEqual([300, 'bottom', [300]])
  })

  it('tells the list of that move at its next report, when that comes before the browser\'s event', () => {
    grow(300, 400)
    whole = 400
    resize()
    measured(400)
    expect([top, heard]).toEqual([300, [300]])
    measured(400)
    expect(heard).toEqual([300])
  })

  // Else the observer moves the view just before the paint, and the list has no rows there yet.
  it('moves the view and tells the list once the reported height is in the page, before the browser delivers sizes', async () => {
    grow(300, 400)
    expect([top, heard]).toEqual([200, []])
    whole = 400
    await Promise.resolve()
    expect([top, heard]).toEqual([300, [300]])
  })

  it('leaves a reader where they went while the reported height was not in the page yet', async () => {
    grow(300, 400)
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }))
    top = 140
    whole = 400
    await Promise.resolve()
    expect([top, place.current.at, heard]).toEqual([140, null, []])
  })

  describe("with the browser's event of the hook's own move still to come", () => {
    /** The observer moves the view to 300, and 50 px are still to be measured. */
    const pending = () => {
      grow(300, 400)
      whole = 450
      resize()
      expect([top, heard]).toEqual([300, []])
    }
    const wheelUp = () => scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -60 }))

    it('follows on after a turn of the wheel that moved nothing', () => {
      pending()
      wheelUp()
      native()
      expect(place.current.at).toBe('bottom')
      measured(450)
      expect([top, place.current.at]).toEqual([350, 'bottom'])
    })

    it('lets the reader go at that very event when the wheel moved the view', () => {
      pending()
      wheelUp()
      top = 240
      native()
      expect([top, place.current.at]).toEqual([240, null])
      measured(450)
      expect(top).toBe(240)
    })

    it("lets the reader go when the wheel's move comes after that event", () => {
      pending()
      wheelUp()
      native()
      top = 240
      native()
      expect([top, place.current.at]).toEqual([240, null])
    })

    it('takes two moves of its own under a held pointer, and their one event, for no drag; then a drag lets go', () => {
      scroller.dispatchEvent(new Event('pointerdown'))
      grow(300, 500)
      whole = 400
      resize()
      whole = 450
      resize()
      expect([top, heard]).toEqual([350, []])
      native()
      expect(place.current.at).toBe('bottom')
      top = 290
      native()
      expect([top, place.current.at]).toEqual([290, null])
    })
  })
})
