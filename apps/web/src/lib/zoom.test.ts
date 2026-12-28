import { describe, expect, it } from 'vitest'

import {
  CLOSE_UP,
  FIT,
  MAX_SCALE,
  actualScale,
  clamp,
  fitsStacked,
  fitted,
  glide,
  needsOriginal,
  pan,
  pinched,
  placement,
  previewWidth,
  toggleAt,
  zoomAt,
  zoomBy,
  zoomOfKey,
  zoomTransform,
} from './zoom'

/** A 800 x 600 pane showing a 4:3 photo, which fills it exactly. */
const pane = { width: 800, height: 600, aspect: 4 / 3 }

describe('zoom', () => {
  it('puts two photos above each other where that shows them larger', () => {
    const phone = { width: 360, height: 700 }
    const window = { width: 1400, height: 800 }
    expect(fitsStacked(phone, [1.5, 1.5])).toBe(true)
    expect(fitsStacked(phone, [0.75, 0.75])).toBe(true)
    expect(fitsStacked(window, [1.5, 1])).toBe(false)
    expect(fitsStacked(window, [4, 4])).toBe(true)
  })

  it('knows its keys', () => {
    const press = (key: string, held = {}) => ({
      key,
      shiftKey: false,
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      ...held,
    })
    const view = { scale: 2, x: 0.5, y: 0.5 }
    expect(zoomOfKey(press('+', { shiftKey: true }))?.(view, pane)).toEqual({ ...view, scale: 4 })
    expect(zoomOfKey(press('='))?.(view, pane)).toEqual({ ...view, scale: 4 })
    expect(zoomOfKey(press('-'))?.(view, pane)).toEqual(FIT)
    expect(zoomOfKey(press('0'))?.(view, pane)).toEqual(FIT)
    expect(zoomOfKey(press('z'))?.(view, pane)).toEqual(FIT)
    expect(zoomOfKey(press('Z'))?.(FIT, pane)).toEqual({ ...view, scale: CLOSE_UP })
    expect(zoomOfKey(press('z'), 5)?.(FIT, pane)).toEqual({ ...view, scale: 5 })
    expect(zoomOfKey(press('1'))).toBeUndefined()
    for (const held of ['ctrlKey', 'metaKey', 'altKey'])
      for (const key of ['+', '-', '0', 'z']) expect(zoomOfKey(press(key, { [held]: true }))).toBeUndefined()
  })

  it('fits a photo by its width or its height', () => {
    expect(fitted(pane)).toEqual({ width: 800, height: 600 })
    expect(fitted({ width: 800, height: 600, aspect: 1 })).toEqual({ width: 600, height: 600 })
    expect(fitted({ width: 800, height: 600, aspect: 2 })).toEqual({ width: 800, height: 400 })
    expect(fitted({ width: 0, height: 600, aspect: 1 })).toEqual({ width: 0, height: 0 })
    expect(fitted({ width: 800, height: 600, aspect: Number.NaN })).toEqual({ width: 0, height: 0 })
  })

  it('keeps the spot under the pointer in place', () => {
    const point = { x: 200, y: 150 }
    const before = placement(FIT, pane)
    const spot = { x: (point.x - before.left) / before.width, y: (point.y - before.top) / before.height }

    const zoomed = zoomAt(FIT, pane, 4, point)
    const after = placement(zoomed, pane)

    expect(zoomed.scale).toBe(4)
    expect(after.left + spot.x * after.width).toBeCloseTo(point.x)
    expect(after.top + spot.y * after.height).toBeCloseTo(point.y)
  })

  it('shows the same relative spot of photos with different resolutions and aspect ratios', () => {
    const view = zoomAt(FIT, pane, 3, { x: 600, y: 200 })
    const wider = { width: 800, height: 600, aspect: 4.08 / 3 }

    const centre = (frame: typeof pane) => {
      const box = placement(view, frame)
      return { x: (frame.width / 2 - box.left) / box.width, y: (frame.height / 2 - box.top) / box.height }
    }

    expect(centre(wider).x).toBeCloseTo(centre(pane).x)
    expect(centre(wider).y).toBeCloseTo(centre(pane).y)
  })

  it('never shrinks below fitting nor grows beyond the largest scale', () => {
    expect(zoomBy(FIT, pane, 0.5)).toEqual(FIT)
    expect(zoomBy({ scale: 20, x: 0.5, y: 0.5 }, pane, 4).scale).toBe(MAX_SCALE)
    expect(zoomBy({ scale: 2, x: 0.3, y: 0.7 }, pane, 0.25)).toEqual(FIT)
    expect(zoomBy(FIT, pane, 0)).toEqual(FIT)
    expect(zoomBy(FIT, { width: 0, height: 0, aspect: 1 }, 2)).toEqual(FIT)
  })

  it('pans only as far as the photo reaches', () => {
    const zoomed = { scale: 2, x: 0.5, y: 0.5 }

    expect(pan(zoomed, pane, 100, 0).x).toBeCloseTo(0.5 - 100 / 1600)
    expect(pan(zoomed, pane, 10_000, 10_000)).toEqual({ scale: 2, x: 0.25, y: 0.25 })
    expect(pan(zoomed, pane, -10_000, -10_000)).toEqual({ scale: 2, x: 0.75, y: 0.75 })
    expect(pan(FIT, pane, 300, 300)).toEqual(FIT)
  })

  it('centres an axis on which the enlarged photo still fits the pane', () => {
    const square = { width: 800, height: 600, aspect: 1 }

    expect(clamp({ scale: 1.2, x: 0.1, y: 0.1 }, square)).toEqual({ scale: 1.2, x: 0.5, y: expect.closeTo(0.4167, 3) })
    expect(clamp({ scale: Number.NaN, x: Number.NaN, y: 0.5 }, pane)).toEqual(FIT)
  })

  it('tells the scale of one photo pixel per screen pixel', () => {
    expect(actualScale(pane, 4000, 1)).toBe(5)
    expect(actualScale(pane, 4000, 2)).toBe(2.5)
    expect(actualScale({ width: 0, height: 0, aspect: 1 }, 4000, 1)).toBe(1)
  })

  it('knows how large the preview of a photo is', () => {
    expect(previewWidth(4032, 3024)).toBe(2048)
    expect(previewWidth(3024, 4032)).toBe(1536)
    expect(previewWidth(1600, 1200)).toBe(1600)
  })

  it('asks for the original once the pane shows more pixels than the preview has', () => {
    const large = { width: 4032, height: 3024 }

    expect(needsOriginal(FIT, pane, large, 1)).toBe(false)
    expect(needsOriginal({ scale: 2, x: 0.5, y: 0.5 }, pane, large, 1)).toBe(false)
    expect(needsOriginal({ scale: 3, x: 0.5, y: 0.5 }, pane, large, 1)).toBe(true)
    expect(needsOriginal(FIT, pane, large, 3)).toBe(true)
    expect(needsOriginal({ scale: 8, x: 0.5, y: 0.5 }, pane, { width: 1600, height: 1200 }, 2)).toBe(false)
  })
})

describe('a double click or tap', () => {
  it('goes close up at the point, keeping the spot under it', () => {
    const view = toggleAt(FIT, pane, { x: 300, y: 300 })
    expect(view.scale).toBe(CLOSE_UP)
    const placed = placement(view, pane)
    expect(placed.left + (300 / 800) * placed.width).toBeCloseTo(300)
    expect(placed.top + (300 / 600) * placed.height).toBeCloseTo(300)
  })

  it('goes as far in as asked', () => {
    expect(toggleAt(FIT, pane, { x: 400, y: 300 }, 7).scale).toBe(7)
  })

  it('stays within the edges at a corner', () => {
    const view = toggleAt(FIT, pane, { x: 0, y: 0 })
    expect(placement(view, pane)).toMatchObject({ left: 0, top: 0 })
  })

  it('goes back to fitting from any zoom', () => {
    expect(toggleAt({ scale: 1.1, x: 0.4, y: 0.6 }, pane, { x: 10, y: 10 })).toEqual(FIT)
  })
})

describe('the move of a fitted photo to a view', () => {
  /** A 3:2 photo in a 1000 x 800 pane: it fits 1000 x 667, with bands above and below. */
  const wide = { width: 1000, height: 800, aspect: 1.5 }

  it('is none for fitting', () => {
    expect(zoomTransform(FIT, wide)).toEqual({ x: 0, y: 0, scale: 1 })
  })

  it('scales from the top left corner and moves the middle back into place', () => {
    const moved = zoomTransform({ scale: 2, x: 0.5, y: 0.5 }, wide)
    expect(moved.scale).toBe(2)
    expect(moved.x).toBeCloseTo(-500)
    expect(moved.y).toBeCloseTo(-1000 / 3)
  })

  it('moves to the spot of the photo the view centres', () => {
    const moved = zoomTransform({ scale: 2, x: 0.25, y: 0.5 }, wide)
    expect(moved.x).toBeCloseTo(0)
  })
})

describe('two fingers', () => {
  it('enlarge the photo between them and take it along', () => {
    const view = pinched(FIT, pane, { x: 400, y: 300 }, 2, { x: 40, y: -30 })
    expect(view.scale).toBe(2)
    expect(placement(view, pane)).toMatchObject({ left: -360, top: -330 })
  })
})

describe('the way from one view to another', () => {
  const close = { scale: 4, x: 0.2, y: 0.7 }

  it('begins and ends there', () => {
    for (const [part, end] of [
      [0, FIT],
      [1, close],
    ] as const) {
      const view = glide(FIT, close, pane, part)
      expect(view.scale).toBeCloseTo(end.scale)
      expect(view.x).toBeCloseTo(end.x)
      expect(view.y).toBeCloseTo(end.y)
    }
  })

  it('moves the edges evenly', () => {
    const [from, to] = [placement(FIT, pane), placement(close, pane)]
    const half = placement(glide(FIT, close, pane, 0.5), pane)
    expect(half.left).toBeCloseTo((from.left + to.left) / 2)
    expect(half.top).toBeCloseTo((from.top + to.top) / 2)
    expect(half.width).toBeCloseTo((from.width + to.width) / 2)
  })

  it('is over at once in a pane without room', () => {
    expect(glide(FIT, close, { width: 0, height: 0, aspect: 1 }, 0.5)).toEqual(close)
  })
})
