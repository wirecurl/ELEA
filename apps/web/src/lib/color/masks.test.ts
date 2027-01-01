import { describe, expect, it } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'
import { invertedMask, shapeAt, tidyMask, withShape } from '@/lib/masks'
import { apart, colorAt, lutOf, pictureOf, subjectOf } from '@/test/scene'

import { masks as cases, scene, skies, sky, subject } from '../../../../../crates/color/mask-cases.json'
import { brightnessMap, leaves } from './brightness'
import { cellsOfMask, cellsShown, coverageOf, coverageSize, openStroke } from './coverage'
import { drawPicture, needsBrightness, needsDetail, needsTints, subjectsIn } from './local'
import { type Subject, subjectIn, subjectMap } from './subject'
import { leavesTint, rowsOf, tintMap } from './tint'

describe('masks', () => {
  const photo = pictureOf(scene)
  const maps = { brightness: brightnessMap(photo), tints: tintMap(photo) }
  const found = {
    ['0a'.repeat(32)]: subjectMap(photo, subjectOf(subject)),
    ['5b'.repeat(32)]: subjectMap(photo, subjectOf(sky)),
  }

  it.each([...cases, ...skies])('draw $adjustments with $masks like the server', ({ adjustments, masks, pixels }) => {
    const drawn = { ...photo, data: photo.data.slice() }
    drawPicture(lutOf(adjustments, masks, photo, 'srgb', found), drawn, maps)
    for (const [place, expected] of pixels) {
      const color = colorAt(drawn, place)
      expect(apart(color, expected), `${place.join()} is ${color.join()}`).toBeLessThanOrEqual(2)
    }
    expect(drawn.data[3]).toBe(255)
  })

  const red = { red: 30, yellow: 15, tolerance: 30 }
  const all: Mask['gradient'] = { from: [2.5, 0], to: [2.9, 0] }

  it('over all of a photo do what its own settings do', () => {
    const [own, masked] = [pictureOf(scene), pictureOf(scene)]
    const settings = { exposure: -1, saturation: 30, clarity: 40, dehaze: 20 }
    drawPicture(lutOf(settings), own)
    drawPicture(lutOf({}, [{ gradient: all, adjustments: settings }], masked), masked)
    const off = own.data.reduce((most, value, index) => Math.max(most, Math.abs(value - masked.data[index])), 0)
    expect(off).toBeLessThanOrEqual(1)
  })

  it('look the same in a smaller copy, by the map of the photo', () => {
    const large = pictureOf(scene, 2)
    const small = pictureOf(scene)
    const masks: Mask[] = [
      {
        gradient: { from: [0.4, 0.05], to: [0.45, 0.4] },
        brightness: { low: 60, high: 100 },
        adjustments: { exposure: -2 },
      },
    ]
    const map = brightnessMap(large)
    const lut = lutOf({}, masks, large)
    drawPicture(lut, large, { brightness: map })
    drawPicture(lut, small, { brightness: map })
    for (const [[column, row]] of cases[3].pixels) {
      const inside = colorAt(large, [2 * column, 2 * row])
      expect(apart(colorAt(small, [column, row]), inside), `${column},${row}`).toBeLessThanOrEqual(6)
    }
  })

  it('may be eight, and the order of them does not matter', () => {
    const masks = Array.from({ length: 8 }, (_, index): Mask => {
      const x = 0.06 + index * 0.12
      return {
        circle: { centre: [x, 0.05], radii: [0.09, 0.09], feather: 80 },
        adjustments: { exposure: (index - 3.5) / 3 },
      }
    })
    const [plain, ...drawn] = [[], masks, masks.toReversed()].map((ordered) => {
      const picture = pictureOf(scene)
      drawPicture(lutOf({ contrast: 10 }, ordered, picture), picture)
      return picture
    })
    const middles = masks.map((_, index) => [Math.round(1200 * (0.06 + index * 0.12)), 63])
    const changes = middles.map((place) => {
      const [before, after] = [plain, drawn[0]].map((picture) =>
        colorAt(picture, place).reduce((sum, value) => sum + value, 0),
      )
      return Math.sign(after - before)
    })
    expect(changes).toEqual([-1, -1, -1, -1, 1, 1, 1, 1])
    for (const place of middles)
      expect(apart(colorAt(drawn[0], place), colorAt(drawn[1], place))).toBeLessThanOrEqual(1)
  })

  it('of a subject are not drawn without its map', () => {
    const drawn = pictureOf(scene)
    const map = '0a'.repeat(32)
    const lut = lutOf({}, [{ gradient: all, parts: [{ subject: { map } }], adjustments: { exposure: 1 } }], photo)
    expect(subjectsIn(lut)).toEqual([map])
    expect(() => drawPicture(lut, drawn, maps)).toThrow('subject')
    expect(drawn.data).toEqual(photo.data)
    // One that changes nothing needs none.
    drawPicture(lutOf({}, [{ subject: { map } }], photo), drawn, maps)
  })

  it('of two subjects are not drawn without either map', () => {
    const drawn = pictureOf(scene)
    const masks: Mask[] = Object.keys(found).map((map) => ({ subject: { map }, adjustments: { exposure: 1 } }))
    for (const [map, one] of Object.entries(found)) {
      const lut = lutOf({}, masks, photo, 'srgb', { [map]: one })
      expect(() => drawPicture(lut, drawn, maps)).toThrow('subject')
    }
    expect(drawn.data).toEqual(photo.data)
    drawPicture(lutOf({}, masks, photo, 'srgb', found), drawn, maps)
    expect(drawn.data).not.toEqual(photo.data)
  })

  it('that change nothing are not drawn', () => {
    const lut = lutOf({ exposure: 1 }, [{ gradient: all }, { gradient: all, adjustments: { exposure: 0 } }], photo)
    expect(lut).not.toHaveProperty('masks')
    expect(lut.local).toBeUndefined()
  })

  it('ask only for the maps they need', () => {
    const needs = (mask: Mask) => {
      const lut = lutOf({}, [{ gradient: all, ...mask }], photo)
      return [needsDetail(lut), needsBrightness(lut), needsTints(lut)]
    }
    expect(needs({ adjustments: { exposure: 1 } })).toEqual([false, false, false])
    expect(needs({ adjustments: { exposure: 1, clarity: -5 } })).toEqual([true, false, false])
    expect(needs({ adjustments: { exposure: 1 }, brightness: { low: 0, high: 50 } })).toEqual([false, true, false])
    expect(needs({ adjustments: { exposure: 1 }, color: red })).toEqual([false, false, true])
  })

  it('can be drawn on pictures of any shape', () => {
    for (const [width, height] of [
      [1, 1],
      [1, 300],
      [700, 1],
      [2300, 3],
    ]) {
      const data = Uint8ClampedArray.from({ length: 4 * width * height }, (_, index) => (index * 31) % 256)
      const picture = { data, width, height }
      expect(brightnessMap(picture).cells.every(Number.isFinite)).toBe(true)
      expect(tintMap(picture).cells.every(Number.isFinite)).toBe(true)
      const ranges = { brightness: { low: 20, high: 80 }, color: red }
      const mask: Mask = { gradient: all, ...ranges, adjustments: { exposure: 1 } }
      drawPicture(lutOf({}, [mask], picture), picture)
    }
  })
})

describe('the coverage of a mask', () => {
  /** What a mask has at a place, 0 to 1, on a photo of these pixels. */
  function at(mask: Mask, [width, height]: number[], [x, y]: number[]): number {
    const cells = cellsOfMask(mask, { width, height })
    const size = coverageSize({ width, height })
    const long = Math.max(width, height)
    const cell = (place: number, side: number, count: number) =>
      Math.min(Math.floor(((place * long) / side) * count), count - 1)
    return cells[cell(y, height, size.height) * size.width + cell(x, width, size.width)] / 255
  }

  it('is measured in the longer side, whatever the shape of the photo', () => {
    const round: Mask = { circle: { centre: [0.1, 0.08], radii: [0.12, 0.12], feather: 100 } }
    for (const size of [
      [4000, 3000],
      [3000, 4000],
      [500, 500],
      [6000, 1000],
    ]) {
      for (const place of [
        [0.16, 0.08],
        [0.04, 0.08],
        [0.1, 0.02],
        [0.1, 0.14],
      ])
        expect(at(round, size, place)).toBeCloseTo(0.5, 1)
    }
  })

  it('grows and shrinks with strokes in turn, and is inverted last', () => {
    const line = [
      [0.2, 0.3],
      [0.6, 0.3],
    ]
    const stroke = (erases: boolean, points = line) => ({ radius: 0.1, softness: 100, erases, points })
    const painted = (...strokes: ReturnType<typeof stroke>[]) => at({ strokes }, [1000, 800], [0.4, 0.35])
    expect(painted(stroke(false))).toBeCloseTo(0.5, 1)
    expect(painted(stroke(false, [...line, line[0]]))).toBeCloseTo(0.5, 1)
    expect(painted(stroke(false), stroke(false))).toBeCloseTo(0.75, 1)
    expect(painted(stroke(false), stroke(true))).toBeCloseTo(0.25, 1)
    expect(painted(stroke(true), stroke(false))).toBeCloseTo(0.5, 1)
    expect(at({ strokes: [stroke(false, [[0.4, 0.4]])] }, [1000, 800], [0.45, 0.4])).toBeCloseTo(0.5, 1)
    expect(at({ strokes: [stroke(false)], inverted: true }, [1000, 800], [0.4, 0.3])).toBeCloseTo(0, 1)
  })

  it('is as wide along a long stroke as its nearest stretch makes it', () => {
    const photo = { width: 500, height: 400 }
    // Back and forth across itself, with stretches of all lengths.
    const points = Array.from({ length: 200 }, (_, n) => [0.5 + 0.4 * Math.sin(n * 1.7), 0.4 + 0.3 * Math.cos(n)])
    for (const radius of [0.02, 0.25]) {
      const cells = cellsOfMask({ strokes: [{ radius, softness: 100, points }] }, photo)
      for (let cell = 0; cell < cells.length; cell += 97) {
        const [x, y] = [((cell % 500) + 0.5) / 500, (Math.floor(cell / 500) + 0.5) / 500]
        const ways = points.slice(1).map(([toX, toY], index) => {
          const [fromX, fromY] = points[index]
          const [wayX, wayY] = [toX - fromX, toY - fromY]
          const along = ((x - fromX) * wayX + (y - fromY) * wayY) / (wayX * wayX + wayY * wayY)
          const part = Math.min(Math.max(along, 0), 1)
          return Math.hypot(x - fromX - part * wayX, y - fromY - part * wayY)
        })
        const off = Math.min(1, Math.min(...ways) / radius)
        expect(Math.abs(cells[cell] - 255 * (1 - off * off * (3 - 2 * off)))).toBeLessThanOrEqual(1)
      }
    }
  })

  const round = (x: number): Mask['circle'] => ({ centre: [x, 0.4], radii: [0.2, 0.2], feather: 0 })

  it('has its parts add to it and take away from it in turn', () => {
    const found = (...parts: NonNullable<Mask['parts']>) =>
      [0.25, 0.5, 0.75, 0.95].map((x) => at({ circle: round(0.4), parts }, [1000, 800], [x, 0.4]))
    expect(found({ circle: round(0.6) })).toEqual([1, 1, 1, 0])
    expect(found({ circle: round(0.6), subtracts: true })).toEqual([1, 0, 0, 0])
    expect(found({ circle: round(0.6), inverted: true })).toEqual([1, 1, 0, 1])
    const [within, last] = [{ circle: round(0.6), subtracts: true, inverted: true }, { circle: round(0.8) }]
    expect(found(within)).toEqual([0, 1, 0, 0])
    expect(found(within, last)).toEqual([0, 1, 1, 1])
    expect(found(last, within)).toEqual([0, 1, 1, 0])
  })

  it('is exactly the rest once it is inverted, whatever its parts are', () => {
    const photo = { width: 300, height: 200 }
    const strokes = [{ radius: 0.1, softness: 70, points: [[0.2, 0.2], [0.7, 0.4]] }] // prettier-ignore
    const mask: Mask = {
      gradient: { from: [0.13, 0.1], to: [0.82, 0.57] },
      parts: [
        { circle: { centre: [0.41, 0.3], radii: [0.33, 0.21], angle: 20, feather: 83 }, subtracts: true },
        { strokes },
        { gradient: { from: [0.91, 0.2], to: [0.24, 0.3] }, subtracts: true, inverted: true },
      ],
    }
    const [all, rest] = [mask, invertedMask(mask)].map((each) => cellsOfMask(each, photo))
    expect(all.some((cell) => cell > 50 && cell < 200)).toBe(true)
    expect([...all].every((cell, index) => cell + rest[index] === 255)).toBe(true)
    expect(tidyMask(invertedMask(invertedMask(mask)))).toEqual(tidyMask(mask))
  })

  it('is kept four to a plane', () => {
    const size = { width: 3, height: 1 }
    const { planes } = coverageOf(
      [1, 2, 3, 4, 5].map((value) => new Uint8Array(3).fill(value)),
      size,
    )
    expect(planes.map((plane) => [...plane.slice(4, 8)])).toEqual([
      [1, 2, 3, 4],
      [5, 0, 0, 0],
    ])
  })
})

describe('a subject', () => {
  const whole = (width: number, height: number): Subject => ({
    width,
    height,
    cells: new Uint8Array(width * height).fill(255),
  })
  /** How many cells across and down there is some of it in. */
  const covered = (subject: Subject, width: number, height: number) => {
    const parts = subjectIn(subject, { width, height })
    const isThere = (part: number) => part > 0.5
    return [
      parts.slice(0, width).filter(isThere).length,
      parts.filter((_, at) => at % width === 0).filter(isThere).length,
    ]
  }

  it('stays where it is under a photo of another shape', () => {
    expect(covered(whole(256, 512), 512, 1024)).toEqual([512, 1024])
    expect(covered(whole(256, 512), 1024, 1024)).toEqual([512, 1024])
    expect(covered(whole(256, 512), 1024, 700)).toEqual([512, 700])
    expect(covered(whole(512, 256), 700, 1024)).toEqual([700, 512])
    // Rounding is no other shape.
    for (const width of [511, 512, 513]) expect(covered(whole(256, 512), width, 1024)).toEqual([width, 1024])
    expect(covered(whole(512, 512), 1024, 1014)).toEqual([1024, 1014])
  })

  it('can be carried to pictures of any shape', () => {
    for (const [width, height] of [
      [1, 1],
      [1, 300],
      [700, 1],
      [2300, 3],
    ]) {
      const data = new Uint8ClampedArray(4 * width * height).fill(128)
      const { cells, parts } = subjectMap({ data, width, height }, whole(3, 1000))
      expect(cells.every(Number.isFinite)).toBe(true)
      expect(parts).toHaveLength(coverageSize({ width, height }).width * coverageSize({ width, height }).height)
    }
  })

  it('has all of a mask that is inverted everywhere else', () => {
    const size = { width: 300, height: 200 }
    const parts = Uint8Array.from({ length: 300 * 200 }, (_, cell) => cell % 256)
    const mask: Mask = {
      subject: { map: '0a'.repeat(32) },
      strokes: [{ radius: 0.1, softness: 70, points: [[0.2, 0.2], [0.7, 0.4]] }], // prettier-ignore
      parts: [{ circle: { centre: [0.4, 0.3], radii: [0.3, 0.2], feather: 80 }, subtracts: true }],
    }
    const [shown, rest] = [mask, invertedMask(mask)].map((each) => cellsShown(each, size, parts))
    expect([...shown].every((cell, index) => cell + rest[index] === 255)).toBe(true)
    expect(cellsShown({ subject: mask.subject }, size, parts)).toEqual(parts)
    expect(cellsShown({ subject: mask.subject, inverted: true }, size, parts)).toEqual(parts.map((part) => 255 - part))
  })
})

describe('a brightness range', () => {
  it('is whole within its ends and fades beyond them', () => {
    for (const brightness of [-0.1, 0, 0.3, 1, 1.2]) expect(leaves({ low: 0, high: 100 }, brightness)).toBe(1)
    for (const [brightness, left] of [
      [0, 0],
      [0.4, 0.5],
      [0.5, 1],
      [0.7, 1],
      [0.8, 0.5],
      [0.9, 0],
    ]) {
      expect(leaves({ low: 50, high: 70 }, brightness)).toBeCloseTo(left)
      expect(leaves({ low: 50, high: 70, inverted: true }, brightness)).toBeCloseTo(1 - left)
    }
  })
})

describe('a colour range', () => {
  it('is whole near its colour, fades beyond that, and further off along the strength of it', () => {
    // 0.045 across, and twice that along.
    const rows = rowsOf({ red: 20, yellow: 0, tolerance: 50 })
    for (const [red, yellow, left] of [
      [0.2, 0, 1],
      [0.2, 0.044, 1],
      [0.2, 0.0675, 0.5],
      [0.2, 0.091, 0],
      [0.111, 0, 1],
      [0.289, 0, 1],
      [0.065, 0, 0.5],
      [0.019, 0, 0],
    ]) {
      expect(leavesTint(rows, false, red, yellow), `${red}, ${yellow}`).toBeCloseTo(left, 2)
      expect(leavesTint(rows, true, red, yellow), `all but ${red}, ${yellow}`).toBeCloseTo(1 - left, 2)
    }
  })

  it('of grey is as wide everywhere, and nothing is too narrow to be there', () => {
    const rows = rowsOf({ red: 0, yellow: 0, tolerance: 0 })
    for (const [red, yellow] of [
      [0.015, 0],
      [0, -0.015],
    ])
      expect(leavesTint(rows, false, red, yellow)).toBeCloseTo(0.5)
    expect(leavesTint(rows, false, 0, 0)).toBe(1)
  })
})

describe('a stroke while it is drawn', () => {
  const photo = { width: 400, height: 300 }
  const points = [
    [0.2, 0.2],
    [0.7, 0.25],
    [0.7, 0.25],
    [0.1, 0.6],
    [1.2, 0.5],
  ]
  const gradient = { from: [0.1, 0.1], to: [0.9, 0.6] }
  const stroke = { radius: 0.07, softness: 60, points: points.toReversed() }

  it.each<[string, Mask]>([
    ['nothing', { strokes: [] }],
    ['a gradient', { gradient }],
    ['strokes, inverted', { strokes: [stroke], inverted: true }],
    [
      'what has parts',
      {
        gradient,
        inverted: true,
        parts: [
          { strokes: [stroke] },
          { circle: { centre: [0.5, 0.3], radii: [0.3, 0.2], feather: 60 }, subtracts: true },
        ],
      },
    ],
  ])('makes of %s what the mask will have there', (_, mask) => {
    for (const erases of [false, true]) {
      const brush = { radius: 0.05, softness: 40, erases }
      const open = openStroke(mask, 0, photo, brush)
      for (const point of points) open.to(point)
      const drawn = cellsOfMask({ ...mask, strokes: [...(mask.strokes ?? []), { ...brush, points }] }, photo)
      const off = drawn.map((value, cell) => Math.abs(value - open.cells[cell]))
      expect(off.reduce((most, each) => Math.max(most, each))).toBeLessThanOrEqual(1)
    }
  })

  it.each([0, 1, 2, 3])('makes of shape %i of several what the mask will have there', (index) => {
    const mask: Mask = {
      gradient,
      parts: [
        { circle: { centre: [0.5, 0.3], radii: [0.3, 0.2], feather: 60 } },
        { strokes: [stroke], subtracts: true, inverted: true },
        // One a brush begins.
        { subtracts: true },
      ],
    }
    const brush = { radius: 0.05, softness: 40 }
    const open = openStroke(mask, index, photo, brush)
    for (const point of points) open.to(point)
    const shape = shapeAt(mask, index) ?? {}
    const strokes = [...(shape.strokes ?? []), { ...brush, points }]
    const drawn = cellsOfMask(withShape(mask, index, { ...shape, strokes }), photo)
    const off = drawn.map((value, cell) => Math.abs(value - open.cells[cell]))
    expect(off.reduce((most, each) => Math.max(most, each))).toBeLessThanOrEqual(1)
    expect(drawn).not.toEqual(cellsOfMask(mask, photo))
  })

  it.each([0, 1, 2])('makes of shape %i of a mask of a subject what the mask will have there', (index) => {
    const subject = { map: '0a'.repeat(32) }
    const mask: Mask = {
      subject,
      parts: [{ circle: { centre: [0.5, 0.3], radii: [0.3, 0.2], feather: 60 } }, { subject, subtracts: true }],
    }
    const parts = Uint8Array.from({ length: photo.width * photo.height }, (_, cell) => (cell % photo.width) / 2)
    for (const erases of [false, true]) {
      const brush = { radius: 0.05, softness: 40, erases }
      const open = openStroke(mask, index, photo, brush, parts)
      for (const point of points) open.to(point)
      const shape = { ...shapeAt(mask, index), strokes: [{ ...brush, points }] }
      const drawn = cellsShown(withShape(mask, index, shape), photo, parts)
      const off = drawn.map((value, cell) => Math.abs(value - open.cells[cell]))
      expect(off.reduce((most, each) => Math.max(most, each))).toBeLessThanOrEqual(1)
    }
  })

  it('changes no cells but those it tells of', () => {
    const open = openStroke({ gradient }, 0, photo, { radius: 0.05, softness: 40 })
    for (const point of points) {
      const before = open.cells.slice()
      const { left, top, width, height } = open.to(point)
      const changed = [...open.cells.keys()].filter((cell) => open.cells[cell] !== before[cell])
      for (const cell of changed) {
        const [x, y] = [cell % photo.width, Math.floor(cell / photo.width)]
        expect(x >= left && x < left + width && y >= top && y < top + height).toBe(true)
      }
    }
  })

  it('leaves what was drawn before as it was', () => {
    const mask: Mask = { strokes: [stroke] }
    const before = cellsOfMask(mask, photo)
    const open = openStroke(mask, 0, photo, { radius: 0.2, softness: 0 })
    open.to([0.5, 0.4])
    expect(cellsOfMask(mask, photo)).toEqual(before)
    expect(open.cells).not.toEqual(before)
  })
})

describe('the strokes of a mask', () => {
  const photo = { width: 1024, height: 768 }
  const dab = (x: number, erases = false) => ({ radius: 0.1, softness: 80, erases, points: [[x, 0.3]] })
  it('are the same whether they came one by one, were taken back or changed', () => {
    const strokes = [dab(0.2), dab(0.3, true), dab(0.35), dab(0.8)]
    const steps = [
      strokes.slice(0, 1),
      strokes.slice(0, 2),
      strokes.slice(0, 3),
      strokes.slice(0, 2),
      [strokes[0], strokes[3]],
      strokes,
      [strokes[1], strokes[0]],
      [],
    ]
    for (const [index, step] of steps.entries()) {
      // A larger photo has the same cells, and nothing is remembered of one that comes once.
      const once = { width: photo.width * (index + 2), height: photo.height * (index + 2) }
      const fresh = cellsOfMask({ strokes: step }, once)
      expect(cellsOfMask({ strokes: step }, photo).every((value, cell) => value === fresh[cell])).toBe(true)
    }
  })

  it('are drawn over the shape they belong to', () => {
    const strokes = [dab(0.5)]
    const half = (from: number, to: number): Mask => ({ gradient: { from: [from, 0.3], to: [to, 0.3] }, strokes })
    const [one, other] = [half(0.1, 0.9), half(0.9, 0.1)].map((mask) => cellsOfMask(mask, photo))
    expect(one[307 * 1024 + 51]).toBeGreaterThan(240)
    expect(other[307 * 1024 + 51]).toBeLessThan(15)
  })
})
