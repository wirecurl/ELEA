import { describe, expect, it } from 'vitest'

import type { Mask } from './api/schema.gen'
import { areMasks, BRUSH_RADII, MAX_POINTS, MAX_STROKES } from './masks'
import { NEW_BRUSH, radiusOn, roomIn, strokeAlong } from './stroke'

const brush = { radius: 0.02, softness: 50 }
const dab = (count = 1): Mask => ({
  strokes: Array.from({ length: count }, () => ({ ...brush, points: [[0.5, 0.5]] })),
})

describe('a brush', () => {
  it('is finer on the photo the closer that is', () => {
    const [far, near] = [1000, 4000].map((long) => radiusOn(NEW_BRUSH, long))
    expect(far).toBeCloseTo(0.02)
    expect(near).toBeCloseTo(far / 4)
  })

  it('stays within what a mask takes', () => {
    expect(radiusOn({ ...NEW_BRUSH, size: 100 }, 100)).toBe(BRUSH_RADII[1])
    expect(radiusOn({ ...NEW_BRUSH, size: 1 }, 100_000)).toBe(BRUSH_RADII[0])
  })
})

describe('a stroke', () => {
  const line = Array.from({ length: 200 }, (_, index) => [0.1 + index / 1000, 0.3])

  it('has the ends of a line only', () => {
    const { points, ...rest } = strokeAlong(line, { ...brush, erases: true }, 3000)
    expect(points).toEqual([
      [0.1, 0.3],
      [0.299, 0.3],
    ])
    expect(rest).toEqual({ ...brush, erases: true })
  })

  it('keeps its corners, and turns back where the pointer did', () => {
    const corner = [...line, ...line.map(([x, y], index) => [x, y + index / 1000]).slice(-1), ...line.toReversed()]
    const { points } = strokeAlong(corner, brush, 3000)
    expect(points).toEqual([
      [0.1, 0.3],
      [0.299, 0.3],
      [0.299, 0.499],
      [0.299, 0.3],
      [0.1, 0.3],
    ])
  })

  it('runs nowhere far beside a curve', () => {
    const circle = Array.from({ length: 500 }, (_, index) => {
      const angle = (index / 499) * 2 * Math.PI
      return [0.5 + 0.2 * Math.cos(angle), 0.4 + 0.2 * Math.sin(angle)]
    })
    const { points } = strokeAlong(circle, brush, 3000)
    expect(points.length).toBeLessThan(80)
    for (const [index, [x, y]] of points.slice(1).entries()) {
      const middle = [(x + points[index][0]) / 2, (y + points[index][1]) / 2]
      expect(Math.abs(Math.hypot(middle[0] - 0.5, middle[1] - 0.4) - 0.2)).toBeLessThan(0.03 * brush.radius + 1e-4)
    }
  })

  it('is one point where the pointer did not go anywhere', () => {
    const still = [
      [0.123456789, 0.5],
      [0.1235, 0.5],
      [0.123456789, 0.5001],
    ]
    expect(strokeAlong(still, brush, 3000).points).toEqual([[0.12346, 0.5]])
    expect(strokeAlong(still.slice(0, 1), brush, 3000).points).toEqual([[0.12346, 0.5]])
  })

  it('has no more points than there is room for', () => {
    const wild = Array.from({ length: 900 }, (_, index) => [(index * 0.37) % 1, (index * 0.61) % 1])
    expect(strokeAlong(wild, brush, 3000).points.length).toBeGreaterThan(800)
    expect(strokeAlong(wild, brush, 50).points.length).toBeLessThanOrEqual(50)
    expect(strokeAlong(wild, brush, 1).points).toHaveLength(1)
  })
})

describe('the room for strokes', () => {
  it('is what the points of all masks leave', () => {
    expect(roomIn([], undefined)).toBe(MAX_POINTS)
    const masks = [dab(3), dab(2)]
    expect(roomIn(masks, masks[0])).toBe(MAX_POINTS - 5)
    expect(roomIn([{ ...dab(3), parts: [dab(4)] }, dab(2)], masks[0])).toBe(MAX_POINTS - 9)
  })

  it('is none in a mask that has all strokes it may have', () => {
    const full = dab(MAX_STROKES)
    expect(areMasks([full])).toBe(true)
    expect(roomIn([full, dab()], full)).toBe(0)
    expect(roomIn([full, dab()], dab())).toBeGreaterThan(0)
  })
})
