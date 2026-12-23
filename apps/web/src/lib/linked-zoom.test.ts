import { describe, expect, it } from 'vitest'

import { changeView, lead, type LinkedView, viewOf, WHOLE } from './linked-zoom'
import { UNEDITED } from './photo-edit'
import { cutOf, type Placed, wholeOf } from './picture-cut'
import { FIT, fitted, MAX_SCALE, pan, type View, zoomAt, zoomBy } from './zoom'

const size = { width: 3000, height: 2000 }
const pane = { width: 600, height: 800 }
const placed = (cut: Placed['cut']): Placed => ({ cut, frame: { ...pane, aspect: cut.width / cut.height } })
const original = placed(wholeOf(size))
const quarter = { left: 0.5, top: 0.25, width: 0.5, height: 0.5 }
const cropped = placed(cutOf({ ...UNEDITED, crop: quarter }, size))
const turned = placed(cutOf({ ...UNEDITED, quarterTurns: 1, crop: quarter }, size))

/** Screen pixels per pixel of the photo. */
const enlarged = (view: View, { cut, frame }: Placed) => (fitted(frame).width * view.scale) / cut.width
const centre = (view: View, { cut }: Placed) => cut.toPhoto(view)
const zoomIn = (frame: Placed['frame'], factor: number) => (view: View) => zoomBy(view, frame, factor)

describe('two pictures of a photo zoomed together', () => {
  it('fit whole at first, however they are cut', () => {
    expect(viewOf(WHOLE, original, cropped)).toEqual(FIT)
    expect(viewOf(WHOLE, cropped, original)).toEqual(FIT)
    expect(lead(original, cropped)).toBeCloseTo(1)
    expect(lead(cropped, original)).toBeCloseTo(-1)
  })

  it.each([
    ['cropped', cropped],
    ['turned', turned],
  ])('show the same part at the same size from twice as large on, beside a %s one', (_, edited) => {
    const [larger, smaller] = lead(original, edited) > 0 ? [edited, original] : [original, edited]
    let linked = changeView(WHOLE, larger, smaller, zoomIn(larger.frame, 2))
    linked = changeView(linked, edited, original, (view) => pan(view, edited.frame, -40, 30))
    const views = { original: viewOf(linked, original, edited), edited: viewOf(linked, edited, original) }

    expect(enlarged(views.original, original)).toBeCloseTo(enlarged(views.edited, edited))
    expect(centre(views.original, original).x).toBeCloseTo(centre(views.edited, edited).x)
    expect(centre(views.original, original).y).toBeCloseTo(centre(views.edited, edited).y)
  })

  it('take up a change of either exactly', () => {
    for (const [one, other] of [
      [original, cropped],
      [cropped, original],
    ] as const) {
      let linked: LinkedView = WHOLE
      for (const factor of [1.3, 1.2, 1.5, 2, 0.7]) {
        const before = viewOf(linked, one, other)
        const wanted = zoomAt(before, one.frame, factor, { x: 350, y: 420 })
        linked = changeView(linked, one, other, () => wanted)
        const after = viewOf(linked, one, other)
        expect(after.scale).toBeCloseTo(wanted.scale)
        expect(after.x).toBeCloseTo(wanted.x)
        expect(after.y).toBeCloseTo(wanted.y)
      }
    }
  })

  it('grow and shrink together', () => {
    let linked: LinkedView = WHOLE
    let last = { original: 1, edited: 1 }
    for (let step = 0; step < 12; step++) {
      linked = changeView(linked, cropped, original, zoomIn(cropped.frame, 1.25))
      const now = { original: viewOf(linked, original, cropped).scale, edited: viewOf(linked, cropped, original).scale }
      expect(now.original).toBeGreaterThan(last.original)
      expect(now.edited).toBeGreaterThan(last.edited)
      last = now
    }
    for (let step = 0; step < 14; step++) linked = changeView(linked, cropped, original, zoomIn(cropped.frame, 0.8))
    expect(viewOf(linked, original, cropped)).toEqual(FIT)
    expect(viewOf(linked, cropped, original)).toEqual(FIT)
  })

  it('stop together before one is enlarged too far, and then stay at the part that shows', () => {
    let linked: LinkedView = WHOLE
    const into = (view: View) => zoomAt(view, cropped.frame, 2, { x: 500, y: 500 })
    for (let step = 0; step < 8; step++) linked = changeView(linked, cropped, original, into)
    const views = [viewOf(linked, original, cropped), viewOf(linked, cropped, original)] as const
    expect(views[0].scale).toBeCloseTo(MAX_SCALE)
    expect(enlarged(views[0], original)).toBeCloseTo(enlarged(views[1], cropped))
    expect(changeView(linked, cropped, original, into)).toBe(linked)
  })

  it('show what is left of a part that the edit cut away', () => {
    // The top left of the photo, a quarter of the way into what the crop took.
    let linked = changeView(WHOLE, original, cropped, zoomIn(original.frame, 4))
    linked = changeView(linked, original, cropped, (view) => pan(view, original.frame, 5000, 5000))
    const edited = viewOf(linked, cropped, original)
    const corner = pan(edited, cropped.frame, 5000, 5000)
    expect(edited).toEqual(corner)
  })

  it('stay whole in a pane that is not laid out yet', () => {
    const unlaid = { cut: cropped.cut, frame: { width: 0, height: 0, aspect: 1.5 } }
    expect(viewOf(WHOLE, original, unlaid)).toEqual(FIT)
    expect(viewOf({ level: 1, point: { x: 1500, y: 1000 } }, original, unlaid).scale).toBe(2)
  })
})
