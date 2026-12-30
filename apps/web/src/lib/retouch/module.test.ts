// @vitest-environment node
import { beforeAll, describe, expect, it } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import type { Rect } from '@/lib/photo-edit'

// `mise run web:module` builds it.
import instantiate from './elea_web.wasm?init'
import {
  type Aim,
  areaAround,
  areasFor,
  changedAreas,
  darken,
  draw,
  type Drawing,
  findEye,
  findPatches,
  lookIn,
  misfitOf,
  type Part,
} from './module'
import { POOR } from './spots'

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

  it('tells where a photo changes with its spots', () => {
    const [dust, scratch] = SPOTS
    expect(changedAreas(instance, SIZE, SPOTS, SPOTS)).toEqual([])
    const [area, ...others] = changedAreas(instance, SIZE, SPOTS, [scratch])
    expect(others).toEqual([])
    expect(area).toEqual({ left: 92, top: 52, width: 16, height: 16 })
    expect(changedAreas(instance, SIZE, [], [dust])).toEqual([area])
    expect(() => changedAreas(instance, SIZE, SPOTS, [{ ...dust, radius: 1 }])).toThrow()
  })

  it('finds what a stroke may show, and says how well that fits', () => {
    const { data } = read(WHOLE)
    const picture = { data, ...SIZE }
    const dust = { radius: 0.02, points: [[0.25, 0.15]] }
    expect(findPatches(instance, { ...dust, others: [] })).toBeUndefined()
    lookIn(instance, picture, { width: 4000, height: 3000 })
    const found = findPatches(instance, { ...dust, others: [] })
    if (!found) throw new Error('nothing found')
    expect(found.misfit).toBeLessThan(POOR)
    const [{ points, from }] = found.pieces
    expect(points).toEqual([[0.25, 0.15]])
    expect(Math.hypot(from[0], from[1])).toBeGreaterThanOrEqual(0.04)

    const scratch = findPatches(instance, {
      radius: 0.02,
      points: [
        [0.5, 0.5],
        [0.65, 0.5],
      ],
      others: [{ radius: 0.02, pieces: found.pieces }],
    })
    expect(scratch?.pieces.flatMap((piece) => piece.points)).toEqual(expect.arrayContaining([[0.65, 0.5]]))

    const spot = { radius: 0.02, pieces: found.pieces }
    expect(misfitOf(instance, spot, [])).toBeCloseTo(found.misfit, 2)
    // On the scratch, and on what another spot hides.
    const onScratch = { radius: 0.02, pieces: [{ points, from: [0.3, 0.35] }] }
    expect(misfitOf(instance, onScratch, [])).toBeGreaterThan(POOR)
    const beside = { radius: 0.02, pieces: [{ points: [[0.25 + from[0], 0.15 + from[1]]], from: [0, 0.2] }] }
    expect(misfitOf(instance, spot, [beside])).toBeUndefined()
    expect(findPatches(instance, { radius: 0.02, points: [[5, 5]], others: [] })).toBeUndefined()
    expect(() => lookIn(instance, { ...picture, data: data.slice(4) }, SIZE)).toThrow()
  })
})

describe('a red eye in the module', () => {
  let instance: WebAssembly.Instance
  beforeAll(async () => {
    instance = await instantiate()
  })

  const PHOTO = { width: 1600, height: 1200 }
  const [ACROSS, DOWN] = [900, 400]
  /** An eye with a pupil that is 14 pixels wide, in skin, with a glint. */
  function colorAt(x: number, y: number): number[] {
    const off = Math.hypot(x + 0.5 - ACROSS, y + 0.5 - DOWN)
    if (Math.hypot(x + 0.5 - ACROSS - 2, y + 0.5 - DOWN + 2) < 1.5) return [250, 248, 245]
    if (off < 7) return [190, 40, 45]
    if (off < 15) return [70, 105, 135]
    if (Math.hypot((x - ACROSS) / 2, y - DOWN) < 17) return [225, 220, 215]
    return [205, 155, 130]
  }
  const partAt = (area: Rect): Part => {
    const pixels = Array.from({ length: area.width * area.height }, (_, index) => [
      ...colorAt(area.left + (index % area.width), area.top + Math.floor(index / area.width)),
      255,
    ])
    return { area, data: new Uint8ClampedArray(pixels.flat()) }
  }
  const aim: Aim = { size: PHOTO, at: [ACROSS / 1600 + 0.002, DOWN / 1600], reach: 0.01, unsure: 1000 }
  const colorIn = ({ area, data }: Part, x: number, y: number) => {
    const at = 4 * ((y - area.top) * area.width + x - area.left)
    return [...data.subarray(at, at + 4)]
  }

  it('is found in no more than the part it asks for, and darkened there', () => {
    const area = areaAround(instance, aim)
    expect(area.width * area.height).toBeLessThan((PHOTO.width * PHOTO.height) / 8)
    const { eye, sure } = findEye(instance, aim, partAt(area))
    expect(sure).toBe(true)
    if (!eye) throw new Error('nothing found')
    expect(eye.at[0] * 1600).toBeCloseTo(ACROSS, -0.5)
    expect(eye.at[1] * 1600).toBeCloseTo(DOWN, -0.5)
    expect(eye.radius * 1600).toBeGreaterThan(7)
    expect(eye.radius * 1600).toBeLessThan(13)

    const around = partAt({ left: 870, top: 370, width: 60, height: 60 })
    const [dark] = darken(instance, [eye], PHOTO, [around])
    expect(dark.area).toEqual(around.area)
    const [red, green, blue, alpha] = colorIn(dark, ACROSS - 3, DOWN + 2)
    expect(red).toBeLessThan(40)
    expect([green, blue, alpha]).toEqual([26, 30, 255])
    // The glint, the iris and the skin.
    for (const [x, y] of [
      [ACROSS + 1, DOWN - 3],
      [ACROSS + 11, DOWN],
      [ACROSS, DOWN + 25],
    ]) {
      expect(colorIn(dark, x, y)).toEqual(colorIn(around, x, y))
    }
  })

  it('is told from none, and from a part that has not what the search takes', () => {
    const beside: Aim = { ...aim, at: [0.2, 0.5] }
    expect(findEye(instance, beside, partAt(areaAround(instance, beside)))).toEqual({ sure: true })
    expect(() => findEye(instance, aim, partAt({ left: 880, top: 380, width: 40, height: 40 }))).toThrow()
  })

  it('is looked for wherever it may be in a preview, which is sure only of one that is there', () => {
    const inPreview: Aim = { ...aim, unsure: undefined }
    const area = areaAround(instance, inPreview)
    expect(area.width).toBeGreaterThan(areaAround(instance, aim).width)
    expect(findEye(instance, inPreview, partAt(area))).toMatchObject({ eye: { least: expect.any(Number) }, sure: true })
    const beside: Aim = { ...inPreview, at: [0.2, 0.5] }
    expect(findEye(instance, beside, partAt(areaAround(instance, beside)))).toEqual({ sure: false })
  })

  it('is not darkened when it cannot be one of the photo', () => {
    const part = partAt({ left: 0, top: 0, width: 4, height: 4 })
    expect(() => darken(instance, [{ at: [2, 0.5], radius: 0.01, least: 2 }], PHOTO, [part])).toThrow()
    expect(() => darken(instance, [{ at: [0.5, 0.5], radius: 1, least: 2 }], PHOTO, [part])).toThrow()
    expect(darken(instance, [], PHOTO, [part])).toEqual([part])
  })
})
