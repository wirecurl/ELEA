import { describe, expect, it } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'

import {
  inPhoto,
  middleOf,
  movedStroke,
  offStroke,
  outlineOf,
  radiusOfSize,
  sizeOfRadius,
  SPOT_SIZES,
  strokeOf,
  withPatchesMoved,
} from './shape'
import { RADII } from './spots'

const RADIUS = 0.02
/** Its lower side is at two thirds. */
const SIZE = { width: 3000, height: 2000 }

const bent = [
  [0.2, 0.2],
  [0.4, 0.2],
  [0.5, 0.35],
  [0.45, 0.6],
  [0.7, 0.6],
]
const spot: RetouchSpot = {
  radius: RADIUS / 2,
  pieces: [
    {
      points: [
        [0.3, 0.3],
        [0.4, 0.3],
      ],
      from: [0, 0.05],
    },
    {
      points: [
        [0.4, 0.3],
        [0.5, 0.3],
      ],
      from: [0.1, -0.05],
    },
  ],
}

describe('a size', () => {
  it('is a radius and back, from the smallest to the largest', () => {
    expect([1, 100].map(radiusOfSize)).toEqual([...RADII])
    for (let size = SPOT_SIZES[0]; size <= SPOT_SIZES[1]; size += 1) expect(sizeOfRadius(radiusOfSize(size))).toBe(size)
  })
})

describe('the outline of a stroke', () => {
  it.each([
    [[[0.3, 0.3]]],
    [
      [
        [0.3, 0.3],
        [0.3, 0.3],
      ],
    ],
    [bent],
    [
      [
        [0.2, 0.2],
        [0.205, 0.2],
      ],
    ],
  ])('is one line a radius away that ends where it begins', (points) => {
    const [line, ...others] = outlineOf(points, RADIUS)
    expect(others).toEqual([])
    expect(line.length).toBeGreaterThan(8)
    expect(line.at(-1)).toEqual(line[0])
    for (const [index, place] of line.entries()) {
      expect(Math.abs(offStroke(place, points) - RADIUS)).toBeLessThan(RADIUS / 100)
      const [x, y] = line[Math.max(index - 1, 0)]
      expect(Math.hypot(place[0] - x, place[1] - y)).toBeLessThan(0.7 * RADIUS)
    }
  })

  it('has a line inside of one that goes around something, and none across itself', () => {
    const points = [
      [0.2, 0.2],
      [0.5, 0.2],
      [0.5, 0.5],
      [0.35, 0.5],
      [0.35, 0.1],
    ]
    const lines = outlineOf(points, RADIUS)
    expect(lines.length).toBeGreaterThan(1)
    expect(lines.flat().every((place) => offStroke(place, points) > 0.99 * RADIUS)).toBe(true)
    expect(lines.flat().some(([x, y]) => Math.abs(x - 0.42) < 0.03 && Math.abs(y - 0.22) < 1e-3)).toBe(true)
  })
})

describe('a spot', () => {
  it('is marked at the middle of what is seen of its stroke, in the piece that is there', () => {
    expect(strokeOf(spot)).toEqual([
      [0.3, 0.3],
      [0.4, 0.3],
      [0.5, 0.3],
    ])
    expect(middleOf(spot, () => true)?.place).toEqual([0.4, 0.3])
    const right = middleOf(spot, ([x]) => x > 0.45)
    expect(right?.place[0]).toBeCloseTo(0.46)
    expect(right?.from).toEqual([0.1, -0.05])
    expect(middleOf(spot, () => false)).toBeUndefined()
  })

  it('is moved as far as the photo goes', () => {
    expect(movedStroke(strokeOf(spot), [0.1, 9], SIZE)).toEqual([
      [0.4, 0.66667],
      [0.5, 0.66667],
      [0.6, 0.66667],
    ])
    expect(movedStroke([[0.1, 0.1]], [-1, -0.05], SIZE)).toEqual([[0, 0.05]])
    expect(inPhoto([1.2, -0.1], SIZE)).toEqual([1, 0])
  })

  it('shows something else all along its stroke, as far as that is in the photo', () => {
    const ways = (by: number[]) => withPatchesMoved(spot, by, SIZE)?.pieces.map(({ from }) => from)
    expect(ways([0.123_456_78, 0.1])).toEqual([
      [0.12346, 0.15],
      [0.22346, 0.05],
    ])
    expect(ways([9, 9])).toEqual([
      [0.39, 0.35667],
      [0.49, 0.25667],
    ])
    // The first piece would show itself.
    expect(ways([0, -0.05])).toBeUndefined()
  })
})
