import { describe, expect, it } from 'vitest'

import {
  FIT,
  MAX_SCALE,
  actualScale,
  clamp,
  fitted,
  needsOriginal,
  pan,
  placement,
  previewWidth,
  zoomAt,
  zoomBy,
} from './zoom'

/** A 800 x 600 pane showing a 4:3 photo, which fills it exactly. */
const pane = { width: 800, height: 600, aspect: 4 / 3 }

describe('zoom', () => {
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
