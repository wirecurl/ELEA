import { describe, expect, it } from 'vitest'

import type { Pixels } from './color/grid'
import { type Box, boxFor, contrastPlace, MOST } from './magnifier'
import { cropOf, draftOf, turn, UNEDITED, wayBackOf } from './photo-edit'
import type { Point } from './projection'

const PANES = [
  { width: 1088, height: 804 },
  { width: 360, height: 300 },
  { width: 360, height: 180 },
  { width: 300, height: 700 },
]
const PARTS = [0.05, 0.3, 0.95]

describe('where a magnifier lies', () => {
  const isApart = ({ left, top, side }: Box, { x, y }: Point, part: number) => {
    const half = (side * part) / 2
    return left >= x + half || left + side <= x - half || top >= y + half || top + side <= y - half
  }

  it('is within the pane and never over what it enlarges, wherever that is', () => {
    for (const pane of PANES) {
      for (const part of PARTS) {
        for (const x of [0, 0.2, 0.5, 0.8, 1]) {
          for (const y of [0, 0.3, 0.5, 1]) {
            const spot = { x: x * pane.width, y: y * pane.height }
            const box = boxFor(spot, pane, part)
            const what = JSON.stringify({ pane, part, spot, box })
            expect(isApart(box, spot, part), what).toBe(true)
            expect(Math.min(box.left, box.top), what).toBeGreaterThan(0)
            expect(box.left + box.side, what).toBeLessThan(pane.width)
            expect(box.top + box.side, what).toBeLessThan(pane.height)
          }
        }
      }
    }
  })

  it('is as large as it may be where there is room, and still of use on a phone', () => {
    expect(boxFor({ x: 544, y: 402 }, PANES[0], 0.2).side).toBe(MOST)
    expect(boxFor({ x: 180, y: 150 }, PANES[1], 0.2).side).toBeGreaterThan(120)
  })

  it('is nowhere in a pane without room for it', () => {
    expect(boxFor({ x: 20, y: 20 }, { width: 40, height: 40 }, 0.2).side).toBe(0)
    expect(boxFor({ x: 0, y: 0 }, { width: 0, height: 0 }, 0.2).side).toBe(0)
  })
})

describe('where a magnifier begins', () => {
  const SIZE = { width: 6000, height: 4000 }

  /** Grey, with stripes of a pixel around some places, whose sides are given from 0 to 1. */
  function picture(...places: (Point & { strength: number })[]): Pixels {
    const [width, height] = [300, 200]
    const data = new Uint8ClampedArray(4 * width * height).fill(120)
    for (const { x, y, strength } of places) {
      for (let row = -8; row <= 8; row += 1) {
        for (let column = -8; column <= 8; column += 2) {
          const index = 4 * ((Math.round(y * height) + row) * width + Math.round(x * width) + column)
          data.fill(120 + strength, index, index + 3)
        }
      }
    }
    return { data, width, height }
  }
  const placeOf = (pixels: Pixels, draft = draftOf(UNEDITED, SIZE), rect = cropOf(draft, SIZE)) =>
    contrastPlace(pixels, wayBackOf(draft, SIZE), SIZE, rect)
  const isNear = (place: Point, { x, y }: Point) => Math.hypot(place.x - x, place.y - y) < 0.06

  it('is the middle of an even photo', () => {
    const { x, y } = placeOf(picture())
    expect([x, y]).toEqual([expect.closeTo(0.5), expect.closeTo(0.5)])
  })

  it('has the most contrast, unless there is nearly as much closer to the middle', () => {
    const [far, near] = [
      { x: 0.2, y: 0.25 },
      { x: 0.6, y: 0.5 },
    ]
    expect(isNear(placeOf(picture({ ...far, strength: 80 }, { ...near, strength: 20 })), far)).toBe(true)
    expect(isNear(placeOf(picture({ ...far, strength: 80 }, { ...near, strength: 70 })), near)).toBe(true)
  })

  it('prefers what is sharp to a large soft edge', () => {
    const pixels = picture({ x: 0.7, y: 0.5, strength: 40 })
    // From dark to light over a fifth of the width.
    for (let index = 0; index < pixels.data.length; index += 4) {
      const column = (index / 4) % pixels.width
      if (column < 120) pixels.data.fill(Math.min(Math.max(column - 40, 0) * 2, 120), index, index + 3)
    }
    expect(isNear(placeOf(pixels), { x: 0.7, y: 0.5 })).toBe(true)
  })

  it('is within what shows of the photo, however that is turned', () => {
    const pixels = picture({ x: 0.1, y: 0.1, strength: 80 }, { x: 0.8, y: 0.3, strength: 40 })
    const turned = turn(draftOf(UNEDITED, SIZE), 1)
    // Turned to the right, the upper right part of the photo is the lower right one.
    const rect = { left: 2000, top: 3000, width: 2000, height: 3000 }
    expect(isNear(placeOf(pixels, turned, rect), { x: 0.8, y: 0.3 })).toBe(true)
  })
})
