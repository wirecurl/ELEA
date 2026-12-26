import { describe, expect, it } from 'vitest'

import { UNEDITED } from './photo-edit'
import { cutOf, viewBetween, wholeOf } from './picture-cut'
import { FIT, fitted } from './zoom'

const size = { width: 3000, height: 2000 }
const pane = { width: 1200, height: 800 }
const quarter = { left: 0.5, top: 0, width: 0.5, height: 0.5 }
const edits = {
  whole: UNEDITED,
  cropped: { ...UNEDITED, crop: quarter },
  turned: { ...UNEDITED, quarterTurns: 1, crop: quarter },
  mirrored: { ...UNEDITED, mirrored: true, quarterTurns: 3, crop: quarter },
  tilted: {
    ...UNEDITED,
    quarterTurns: 1,
    straighten: -3,
    perspective: { vertical: 70, horizontal: -30 },
    crop: { left: 0.2, top: 0.3, width: 0.5, height: 0.4 },
  },
  straightened: { ...UNEDITED, straighten: 12.5, crop: { left: 0.3, top: 0.3, width: 0.4, height: 0.4 } },
}

describe('a cut', () => {
  it('knows where a spot of the picture lies in the photo', () => {
    expect(cutOf(edits.cropped, size).toPhoto({ x: 0, y: 1 })).toEqual({ x: 1500, y: 1000 })
    // Turned clockwise, the top right of the picture is the top left of the photo.
    const corner = cutOf({ ...UNEDITED, quarterTurns: 1 }, size).toPhoto({ x: 1, y: 0 })
    expect(corner.x).toBeCloseTo(0)
    expect(corner.y).toBeCloseTo(0)
    expect(cutOf({ ...UNEDITED, mirrored: true }, size).toPhoto({ x: 0, y: 0.5 })).toEqual({ x: 3000, y: 1000 })
  })

  it.each(Object.entries(edits))('finds the way back when %s', (_, edit) => {
    const cut = cutOf(edit, size)
    const spot = cut.toPicture(cut.toPhoto({ x: 0.2, y: 0.7 }))
    expect(spot.x).toBeCloseTo(0.2)
    expect(spot.y).toBeCloseTo(0.7)
  })
})

describe('the view of another picture of a photo', () => {
  const placed = (edit: (typeof edits)[keyof typeof edits]) => {
    const cut = cutOf(edit, size)
    return { cut, frame: { ...pane, aspect: cut.width / cut.height } }
  }
  const original = { cut: wholeOf(size), frame: { ...pane, aspect: 1.5 } }

  it('fits when the other one does', () => {
    expect(viewBetween(FIT, placed(edits.cropped), original)).toEqual(FIT)
  })

  it.each(Object.entries(edits))('shows the same part as large when %s', (_, edit) => {
    const from = placed(edit)
    const view = { scale: 4, x: 0.5, y: 0.4 }
    const there = viewBetween(view, from, original)
    const point = from.cut.toPhoto(view)
    const pixel = (scale: number, { cut, frame }: typeof from) =>
      ((fitted(frame).width * scale) / cut.width) * cut.enlargement(point)
    expect(pixel(there.scale, original)).toBeCloseTo(pixel(view.scale, from))
    expect(there.x * size.width).toBeCloseTo(point.x)
    expect(there.y * size.height).toBeCloseTo(point.y)
    const back = viewBetween(there, original, from)
    expect(back.scale).toBeCloseTo(4)
    expect(back.x).toBeCloseTo(0.5)
    expect(back.y).toBeCloseTo(0.4)
  })

  it('stays at the edge of a crop that ends before the part', () => {
    const there = viewBetween({ scale: 4, x: 0.2, y: 0.8 }, original, placed(edits.cropped))
    // The crop is the top right quarter; the closest it has is its bottom left corner.
    expect(there).toEqual({ scale: 2, x: 0.25, y: 0.75 })
  })

  it('fits a crop smaller than what was shown', () => {
    expect(viewBetween({ scale: 1.5, x: 0.5, y: 0.5 }, original, placed(edits.cropped))).toEqual(FIT)
  })

  it('fits while the pane has no size', () => {
    const nowhere = { ...original, frame: { width: 0, height: 0, aspect: 1.5 } }
    expect(viewBetween({ scale: 4, x: 0.5, y: 0.5 }, placed(edits.cropped), nowhere)).toEqual(FIT)
  })
})
