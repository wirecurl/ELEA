// @vitest-environment node
import { beforeAll, describe, expect, it } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import type { Rect } from '@/lib/photo-edit'

// `mise run web:module` builds it.
import instantiate from './elea_web.wasm?init'
import { areasFor, draw, type Drawing, type Part } from './module'

const SIZE = { width: 400, height: 300 }
const WHOLE = { left: 0, top: 0, ...SIZE }

/** Dust at 100, 60 and a scratch from 200, 200 to 260, 200. */
const SPOTS: RetouchSpot[] = [
  { radius: 0.02, pieces: [{ points: [[0.25, 0.15]], from: [0.1, 0] }] },
  {
    radius: 0.02,
    copies: true,
    pieces: [
      {
        points: [
          [0.5, 0.5],
          [0.575, 0.5],
        ],
        from: [0, -0.1],
      },
      {
        points: [
          [0.575, 0.5],
          [0.65, 0.5],
        ],
        from: [0, 0.1],
      },
    ],
  },
]

const isMarked = (x: number, y: number) =>
  Math.hypot(x - 100, y - 60) < 5 || (Math.abs(y - 200) < 3 && x >= 200 && x <= 260)

/** The pixels of an area: a slope with dark marks on it. */
function read(area: Rect): Part {
  const data = new Uint8ClampedArray(area.width * area.height * 4).fill(255)
  for (let row = 0; row < area.height; row += 1) {
    for (let column = 0; column < area.width; column += 1) {
      const [x, y] = [area.left + column, area.top + row]
      const color = isMarked(x, y) ? [10, 10, 10] : [100 + x / 4, 120, 200 - y / 4]
      data.set(color, 4 * (row * area.width + column))
    }
  }
  return { area, data }
}

/** The pixels of a photo after what was drawn of it. */
function laid(parts: readonly Part[]): Uint8ClampedArray {
  const { data } = read(WHOLE)
  for (const { area, data: drawn } of parts) {
    for (let row = 0; row < area.height; row += 1) {
      const start = 4 * row * area.width
      data.set(drawn.subarray(start, start + 4 * area.width), 4 * ((area.top + row) * SIZE.width + area.left))
    }
  }
  return data
}
const at = (data: Uint8ClampedArray, x: number, y: number) => [
  ...data.subarray(4 * (y * SIZE.width + x), 4 * (y * SIZE.width + x) + 4),
]

describe('the module of crates/web', () => {
  let instance: WebAssembly.Instance
  beforeAll(async () => {
    instance = await instantiate()
  })
  const drawing: Drawing = { spots: SPOTS, size: SIZE, within: WHOLE }

  it('draws what is around a mark in its place, from no more of the photo than it asks for', () => {
    const areas = areasFor(instance, drawing)
    const pixels = areas.reduce((sum, { width, height }) => sum + width * height, 0)
    expect(pixels).toBeGreaterThan(0)
    expect(pixels).toBeLessThan((SIZE.width * SIZE.height) / 2)
    const drawn = laid(draw(instance, drawing, areas.map(read)))
    for (const [x, y] of [
      [100, 60],
      [97, 62],
      [230, 200],
      [215, 199],
    ]) {
      const [red, green, blue, alpha] = at(drawn, x, y)
      expect(Math.abs(red - (100 + x / 4))).toBeLessThan(12)
      expect(green).toBeCloseTo(120, -1)
      expect(Math.abs(blue - (200 - y / 4))).toBeLessThan(12)
      expect(alpha).toBe(255)
    }
    expect(at(drawn, 300, 100)).toEqual(at(read(WHOLE).data, 300, 100))
    expect(drawn).toEqual(laid(draw(instance, drawing, [read(WHOLE)])))
  })

  it('draws a part of the photo as it would be in all of it', () => {
    const within = { left: 90, top: 50, width: 12, height: 30 }
    const [whole, ...others] = draw(
      instance,
      { ...drawing, within },
      areasFor(instance, { ...drawing, within }).map(read),
    )
    expect(others).toEqual([])
    expect(whole.area).toEqual({ left: 92, top: 52, width: 10, height: 16 })
    const all = laid(draw(instance, drawing, [read(WHOLE)]))
    expect(at(laid([whole]), 95, 60)).toEqual(at(all, 95, 60))
  })

  it('has nothing to do where there is no spot', () => {
    const within = { left: 300, top: 0, width: 50, height: 50 }
    expect(areasFor(instance, { ...drawing, within })).toEqual([])
    expect(draw(instance, { ...drawing, within }, [])).toEqual([])
    expect(areasFor(instance, { ...drawing, spots: [] })).toEqual([])
  })

  it('does not draw from less than it needs, nor what is no spot of the photo', () => {
    expect(() => draw(instance, drawing, [read({ left: 0, top: 0, width: 64, height: 64 })])).toThrow()
    const beyond: RetouchSpot = { radius: 0.02, pieces: [{ points: [[0.25, 0.15]], from: [0.9, 0] }] }
    expect(() => areasFor(instance, { ...drawing, spots: [beyond] })).toThrow()
    const short = { area: { left: 0, top: 0, width: 10, height: 10 }, data: new Uint8ClampedArray(4) }
    expect(() => draw(instance, drawing, [short])).toThrow()
  })
})
