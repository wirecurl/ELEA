import { describe, expect, it } from 'vitest'

import type { PhotoEdit } from '@/lib/api/schema.gen'

import cases from '../../../../crates/protocol/edit-cases.json'
import {
  cropOf,
  type Draft,
  dragged,
  draftOf,
  type Grip,
  mirror,
  moved,
  photoMatrix,
  photoSize,
  pixelsOf,
  type Ratio,
  sameEdit,
  settingsOf,
  type Size,
  straightenTo,
  turn,
  turnedSize,
  UNEDITED,
  withRatio,
  withUpright,
} from './photo-edit'

const LANDSCAPE = { width: 4000, height: 3000 }
const PORTRAIT = { width: 3000, height: 4000 }

const start = (size: Size, edit: Partial<PhotoEdit> = {}) => draftOf({ ...UNEDITED, ...edit }, size)

/** Checks an edit as the server does. */
function expectValid(edit: PhotoEdit, size: Size) {
  const { crop, straighten } = edit
  const frame = turnedSize(size, edit.quarterTurns)
  expect(crop.left).toBeGreaterThanOrEqual(0)
  expect(crop.top).toBeGreaterThanOrEqual(0)
  expect(crop.left + crop.width).toBeLessThanOrEqual(1 + Number.EPSILON)
  expect(crop.top + crop.height).toBeLessThanOrEqual(1 + Number.EPSILON)
  expect(crop.width * frame.width).toBeGreaterThanOrEqual(Math.min(64, frame.width) - 0.5)
  expect(crop.height * frame.height).toBeGreaterThanOrEqual(Math.min(64, frame.height) - 0.5)
  const angle = (straighten * Math.PI) / 180
  for (const cornerX of [crop.left, crop.left + crop.width]) {
    for (const cornerY of [crop.top, crop.top + crop.height]) {
      const [x, y] = [(cornerX - 0.5) * frame.width, (cornerY - 0.5) * frame.height]
      const across = Math.abs(x * Math.cos(angle) + y * Math.sin(angle)) / frame.width
      const down = Math.abs(y * Math.cos(angle) - x * Math.sin(angle)) / frame.height
      expect(Math.max(across, down)).toBeLessThanOrEqual(0.5 + 1e-6)
    }
  }
}

describe('the picture the editor shows', () => {
  it.each(cases.map((entry, index) => ({ ...entry, index })))('is the one the server draws, case $index', (entry) => {
    const { edit, result, points } = entry
    const size = { width: entry.width, height: entry.height }
    const cut = pixelsOf(edit.crop, turnedSize(size, edit.quarterTurns))
    expect({ width: cut.width, height: cut.height }).toEqual(result)

    const [a, b, c, d, e, f] = photoMatrix(edit, size)
    const inside = (value: number, side: number) => Math.min(Math.max(value, 0.5), side - 0.5)
    for (const { pixel, shows } of points) {
      const [x, y] = [cut.left + (pixel[0] ?? 0) + 0.5 - e, cut.top + (pixel[1] ?? 0) + 0.5 - f]
      const determinant = a * d - b * c
      expect(inside((x * d - y * c) / determinant, size.width)).toBeCloseTo(shows[0] ?? NaN, 2)
      expect(inside((y * a - x * b) / determinant, size.height)).toBeCloseTo(shows[1] ?? NaN, 2)
    }
  })

  it('is as much larger as the photo is shown', () => {
    const edit = { mirrored: true, quarterTurns: 1, straighten: 4 }
    const [a, b, c, d, x, y] = photoMatrix(edit, LANDSCAPE)
    expect(photoMatrix(edit, LANDSCAPE, 0.1)).toEqual([a, b, c, d, x * 0.1, y * 0.1])
  })
})

describe('turning and mirroring', () => {
  const draft = start(LANDSCAPE, {
    straighten: 3,
    crop: { left: 0.125, top: 0.25, width: 0.5, height: 0.25 },
  })

  it('turns the crop along and ends where it began', () => {
    const once = turn(draft, 1)
    expect(once.quarterTurns).toBe(1)
    expect(once.area).toEqual({ left: 0.5, top: 0.125, width: 0.25, height: 0.5 })
    expect(turn(once, 3)).toEqual(draft)
  })

  it('mirrors what is shown, also of a turned photo', () => {
    const turned = turn(draft, 1)
    const flipped = mirror(turned)
    expect(flipped).toMatchObject({ mirrored: true, quarterTurns: 3, straighten: -3 })
    const size = LANDSCAPE
    const frame = turnedSize(size, 1)
    const [a, b, c, d, e, f] = photoMatrix(turned, size)
    const [a2, b2, c2, d2, e2, f2] = photoMatrix(flipped, size)
    for (const [x, y] of [
      [0, 0],
      [700, 1900],
    ] as const) {
      expect(a2 * x + c2 * y + e2).toBeCloseTo(frame.width - (a * x + c * y + e), 6)
      expect(b2 * x + d2 * y + f2).toBeCloseTo(b * x + d * y + f, 6)
    }
    expect(mirror(flipped)).toEqual(turned)
  })

  it('knows an edit that shows the photo as it is', () => {
    let round = start(LANDSCAPE)
    for (let quarter = 0; quarter < 4; quarter += 1) round = turn(round, 1)
    expect(sameEdit(settingsOf(round, LANDSCAPE), UNEDITED)).toBe(true)
    expect(settingsOf(mirror(mirror(round)), LANDSCAPE)).toEqual(UNEDITED)
    expect(sameEdit(settingsOf(mirror(round), LANDSCAPE), UNEDITED)).toBe(false)
  })
})

describe('straightening', () => {
  it('cuts the empty corners away and gives them back', () => {
    const tilted = straightenTo(start(LANDSCAPE), LANDSCAPE, 5)
    const { crop } = settingsOf(tilted, LANDSCAPE)
    // The largest crop of the same shape: 1 / (cos 5° + 4/3 sin 5°).
    expect(crop.width).toBeCloseTo(0.89896, 4)
    expect(crop.left).toBeCloseTo((1 - crop.width) / 2, 6)
    expectValid(settingsOf(tilted, LANDSCAPE), LANDSCAPE)
    expect(settingsOf(straightenTo(tilted, LANDSCAPE, 0), LANDSCAPE)).toEqual(UNEDITED)
  })

  it('keeps a crop that still fits where it is', () => {
    const crop = { left: 0.4, top: 0.4, width: 0.2, height: 0.2 }
    const tilted = settingsOf(straightenTo(start(LANDSCAPE, { crop }), LANDSCAPE, 10), LANDSCAPE)
    expect(tilted.crop.left).toBeCloseTo(0.4, 9)
    expect(tilted.crop.width).toBeCloseTo(0.2, 9)
  })

  it('moves a crop out of a corner that turned away, without shrinking it', () => {
    const crop = { left: 0, top: 0, width: 0.2, height: 0.2 }
    const edit = settingsOf(straightenTo(start(LANDSCAPE, { crop }), LANDSCAPE, 20), LANDSCAPE)
    expect(edit.crop.width).toBeCloseTo(0.2, 9)
    expect(edit.crop.left).toBeGreaterThan(0)
    expectValid(edit, LANDSCAPE)
  })

  it('goes in tenths of a degree and stays in range', () => {
    expect(straightenTo(start(LANDSCAPE), LANDSCAPE, 1.2345).straighten).toBe(1.2)
    expect(straightenTo(start(LANDSCAPE), LANDSCAPE, 90).straighten).toBe(45)
    expect(straightenTo(start(LANDSCAPE), LANDSCAPE, -90).straighten).toBe(-45)
    expect(Object.is(straightenTo(start(LANDSCAPE), LANDSCAPE, -0.01).straighten, 0)).toBe(true)
  })

  it('stops where a small photo would be cut to less than 64 pixels', () => {
    const small = { width: 80, height: 80 }
    const { straighten } = straightenTo(start(small), small, 45)
    expect(straighten).toBeGreaterThan(5)
    expect(straighten).toBeLessThan(45)
    expectValid(settingsOf(straightenTo(start(small), small, 45), small), small)
    const strip = { width: 900, height: 40 }
    expect(straightenTo(start(strip), strip, 10).straighten).toBe(0)
  })

  it.each([LANDSCAPE, PORTRAIT, { width: 23216, height: 2700 }, { width: 301, height: 299 }])(
    'fits a photo of $width x $height at every angle, turned or not',
    (size) => {
      for (const crop of [UNEDITED.crop, { left: 0.7, top: 0, width: 0.3, height: 0.9 }]) {
        for (let degrees = -45; degrees <= 45; degrees += 2.5) {
          for (const draft of [start(size, { crop }), turn(start(size, { crop }), 1)]) {
            expectValid(settingsOf(straightenTo(draft, size, degrees), size), size)
          }
        }
      }
    },
  )
})

describe('ratios', () => {
  const shape = (draft: Draft, size: Size) => {
    const { width, height } = cropOf(draft, size)
    return width / height
  }

  it.each<[Ratio, number]>([
    ['original', 4 / 3],
    ['square', 1],
    ['4:3', 4 / 3],
    ['3:2', 3 / 2],
    ['16:9', 16 / 9],
  ])('keeps the crop to %s', (ratio, expected) => {
    expect(shape(withRatio(start(LANDSCAPE), LANDSCAPE, ratio), LANDSCAPE)).toBeCloseTo(expected, 9)
    expect(shape(withRatio(start(PORTRAIT), PORTRAIT, ratio), PORTRAIT)).toBeCloseTo(1 / expected, 9)
    const across = withUpright(withRatio(start(PORTRAIT), PORTRAIT, ratio), PORTRAIT, false)
    expect(shape(across, PORTRAIT)).toBeCloseTo(expected, 9)
  })

  it('loses nothing by trying them one after the other', () => {
    let draft = start(LANDSCAPE)
    for (const ratio of ['square', '16:9', 'free'] as const) draft = withRatio(draft, LANDSCAPE, ratio)
    expect(settingsOf(draft, LANDSCAPE)).toEqual(UNEDITED)
  })

  it('stays with the ratio when the photo is turned', () => {
    const turned = turn(withRatio(start(LANDSCAPE), LANDSCAPE, '16:9'), 1)
    expect(shape(turned, LANDSCAPE)).toBeCloseTo(9 / 16, 9)
  })

  it('leaves out a ratio that a small photo has no room for', () => {
    const small = { width: 90, height: 64 }
    const draft = start(small)
    expect(withRatio(draft, small, '16:9')).toBe(draft)
    expect(withRatio(draft, small, 'square').ratio).toBe('square')
  })

  it('grows a small crop to one whose sides both are large enough', () => {
    const draft = start(LANDSCAPE, { crop: { left: 0.5, top: 0.5, width: 0.016, height: 0.022 } })
    const edit = settingsOf(withRatio(draft, LANDSCAPE, '16:9'), LANDSCAPE)
    expectValid(edit, LANDSCAPE)
  })
})

describe('drawing the crop', () => {
  const crop = { left: 0.25, top: 0.25, width: 0.5, height: 0.5 }

  it('drags its corners and sides', () => {
    const draft = start(LANDSCAPE, { crop })
    expect(cropOf(dragged(draft, LANDSCAPE, { x: -1, y: -1 }, -400, 300), LANDSCAPE)).toEqual({
      left: 600,
      top: 1050,
      width: 2400,
      height: 1200,
    })
    expect(cropOf(dragged(draft, LANDSCAPE, { x: 1, y: 0 }, 100, 999), LANDSCAPE)).toMatchObject({
      left: 1000,
      top: 750,
      width: 2100,
      height: 1500,
    })
  })

  it('stops at the edge of the photo and slides along it', () => {
    const draft = dragged(start(LANDSCAPE, { crop }), LANDSCAPE, { x: 1, y: 1 }, 5000, 100)
    const { left, width, height } = cropOf(draft, LANDSCAPE)
    expect(left + width).toBeCloseTo(4000, 6)
    expect(height).toBeCloseTo(1600, 6)
    const along = cropOf(moved(draft, LANDSCAPE, 50, -200), LANDSCAPE)
    expect(along.left).toBeCloseTo(1000, 6)
    expect(along.top).toBeCloseTo(550, 6)
  })

  it('never turns inside out or below 64 pixels', () => {
    const { width, height } = cropOf(
      dragged(start(LANDSCAPE, { crop }), LANDSCAPE, { x: -1, y: 1 }, 9000, -9000),
      LANDSCAPE,
    )
    expect(width).toBeCloseTo(64, 6)
    expect(height).toBeCloseTo(64, 6)
  })

  it('keeps a chosen ratio, with the opposite corner in place', () => {
    const draft = withRatio(start(LANDSCAPE, { crop }), LANDSCAPE, 'square')
    const before = cropOf(draft, LANDSCAPE)
    const after = cropOf(dragged(draft, LANDSCAPE, { x: -1, y: -1 }, 300, 100), LANDSCAPE)
    expect(after.width).toBeCloseTo(after.height, 6)
    expect(after.width).toBeCloseTo(before.width - 100, 6)
    expect(after.left + after.width).toBeCloseTo(before.left + before.width, 6)
    expect(after.top + after.height).toBeCloseTo(before.top + before.height, 6)
  })

  it('stays inside a straightened photo wherever it is dragged', () => {
    const grips: Grip[] = [
      { x: -1, y: -1 },
      { x: 1, y: -1 },
      { x: 0, y: 1 },
      { x: -1, y: 0 },
    ]
    for (const ratio of ['free', '3:2'] as const) {
      for (const grip of grips) {
        for (const [x, y] of [
          [900, -700],
          [-5000, 5000],
          [40, 3000],
        ] as const) {
          const draft = withRatio(straightenTo(start(LANDSCAPE, { crop }), LANDSCAPE, 12), LANDSCAPE, ratio)
          expectValid(settingsOf(dragged(draft, LANDSCAPE, grip, x, y), LANDSCAPE), LANDSCAPE)
          expectValid(settingsOf(moved(draft, LANDSCAPE, x, y), LANDSCAPE), LANDSCAPE)
        }
      }
    }
  })
})

describe('the size an edit starts from', () => {
  it('is that of the file, as it is displayed', () => {
    expect(photoSize({ width: 4001, height: 3000 }, { width: 2048, height: 1536 })).toEqual({
      width: 4001,
      height: 3000,
    })
    expect(photoSize({ width: 4001, height: 3000 }, { width: 1536, height: 2048 })).toEqual({
      width: 3000,
      height: 4001,
    })
  })

  it('is that of the preview when the file is unknown or of another shape', () => {
    const preview = { width: 2048, height: 1365 }
    expect(photoSize(undefined, preview)).toBe(preview)
    expect(photoSize({ width: null, height: null }, preview)).toBe(preview)
    expect(photoSize({ width: 5000, height: 5000 }, preview)).toBe(preview)
  })
})

describe('light and colour', () => {
  const adjustments = { exposure: 0.5, look: { name: 'deep', strength: 80 } }

  it('stay as they are when the photo is turned, mirrored, straightened and cropped', () => {
    const draft = straightenTo(mirror(turn(start(LANDSCAPE, { adjustments }), 1)), PORTRAIT, 3)
    expect(settingsOf(moved(draft, LANDSCAPE, 5, 5), LANDSCAPE).adjustments).toEqual(adjustments)
  })

  it('are part of what makes two edits the same, and left out when they are neutral', () => {
    const edit = { ...UNEDITED, adjustments }
    expect([sameEdit(edit, UNEDITED), sameEdit(edit, { ...edit })]).toEqual([false, true])
    const neutral = settingsOf(start(LANDSCAPE, { adjustments: { contrast: 0 } }), LANDSCAPE)
    expect('adjustments' in neutral).toBe(false)
    expect(sameEdit(neutral, UNEDITED)).toBe(true)
  })
})
