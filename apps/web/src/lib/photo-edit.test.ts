import { describe, expect, it } from 'vitest'

import type { PhotoEdit, RedEye, RetouchSpot } from '@/lib/api/schema.gen'

import crops from '../../../../crates/protocol/crop-cases.json'
import cases from '../../../../crates/protocol/edit-cases.json'
import tilted from '../../../../crates/protocol/perspective-cases.json'
import {
  cropOf,
  type Draft,
  dragged,
  draftOf,
  type Grip,
  isKnown,
  isPlain,
  levelled,
  lyingOf,
  mirror,
  mostEnlarged,
  moved,
  photoMatrix,
  photoSize,
  photoTransform,
  pixelsOf,
  type Ratio,
  sameEdit,
  settingsOf,
  type Size,
  straightenTo,
  tiltOf,
  tiltTo,
  turn,
  turnedSize,
  UNEDITED,
  wayBackOf,
  withRatio,
  withUpright,
} from './photo-edit'
import { enlargement, pointOf } from './projection'

const LANDSCAPE = { width: 4000, height: 3000 }
const PORTRAIT = { width: 3000, height: 4000 }

const start = (size: Size, edit: Partial<PhotoEdit> = {}) => draftOf({ ...UNEDITED, ...edit }, size)

/** Checks an edit as the server does. */
function expectValid(edit: PhotoEdit, size: Size) {
  const { crop } = edit
  const frame = turnedSize(size, edit.quarterTurns)
  expect(crop.left).toBeGreaterThanOrEqual(0)
  expect(crop.top).toBeGreaterThanOrEqual(0)
  expect(crop.left + crop.width).toBeLessThanOrEqual(1 + Number.EPSILON)
  expect(crop.top + crop.height).toBeLessThanOrEqual(1 + Number.EPSILON)
  expect(crop.width * frame.width).toBeGreaterThanOrEqual(Math.min(64, frame.width) - 0.5)
  expect(crop.height * frame.height).toBeGreaterThanOrEqual(Math.min(64, frame.height) - 0.5)
  const back = wayBackOf(edit, size)
  for (const cornerX of [crop.left, crop.left + crop.width]) {
    for (const cornerY of [crop.top, crop.top + crop.height]) {
      const { x, y } = pointOf(back, { x: cornerX * frame.width, y: cornerY * frame.height })
      expect(Math.max(Math.abs(x / size.width - 0.5), Math.abs(y / size.height - 0.5))).toBeLessThanOrEqual(0.5 + 1e-6)
    }
  }
}

const EYE: RedEye = { at: [0.4, 0.3], radius: 0.01, least: 2 }
const SPOT: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }

describe('the picture the editor shows', () => {
  it.each([...cases, ...tilted.pictures].map((entry, index) => ({ ...entry, index })))(
    'is the one the server draws, case $index',
    (entry) => {
      const { edit, result, points } = entry
      const size = { width: entry.width, height: entry.height }
      const cut = pixelsOf(edit.crop, turnedSize(size, edit.quarterTurns))
      expect({ width: cut.width, height: cut.height }).toEqual(result)

      const back = wayBackOf(edit, size)
      const inside = (value: number, side: number) => Math.min(Math.max(value, 0.5), side - 0.5)
      for (const { pixel, shows } of points) {
        const spot = { x: cut.left + (pixel[0] ?? 0) + 0.5, y: cut.top + (pixel[1] ?? 0) + 0.5 }
        const { x, y } = pointOf(back, spot)
        expect(inside(x, size.width)).toBeCloseTo(shows[0] ?? NaN, 2)
        expect(inside(y, size.height)).toBeCloseTo(shows[1] ?? NaN, 2)
        const there = pointOf(lyingOf(edit, size), { x, y })
        expect(there.x).toBeCloseTo(spot.x, 6)
        expect(there.y).toBeCloseTo(spot.y, 6)
      }
    },
  )

  it('is as much larger as the photo is shown', () => {
    const edit = { mirrored: true, quarterTurns: 1, straighten: 4 }
    const [a, b, c, d, x, y] = photoMatrix(edit, LANDSCAPE)
    expect(photoMatrix(edit, LANDSCAPE, 0.1)).toEqual([a, b, c, d, x * 0.1, y * 0.1])
  })
})

describe('the CSS transform of a photo', () => {
  it('is a plain matrix without a perspective, also with an empty one', () => {
    const edit = { mirrored: true, quarterTurns: 1, straighten: 4 }
    const plain = `matrix(${photoMatrix(edit, LANDSCAPE, 0.1).join()})`
    expect(photoTransform(edit, LANDSCAPE, 0.1)).toBe(plain)
    expect(photoTransform({ ...edit, perspective: { vertical: 0 } }, LANDSCAPE, 0.1)).toBe(plain)
  })

  it('takes every point of a smaller photo to where a perspective shows it', () => {
    const edit = { mirrored: true, quarterTurns: 3, straighten: 4, perspective: { vertical: 80, horizontal: -35 } }
    const numbers = photoTransform(edit, LANDSCAPE, 0.25)
      .match(/-?[\d.]+(e-?\d+)?/g)
      ?.slice(1)
      .map(Number)
    if (numbers?.length !== 16) throw new Error('no matrix3d')
    for (const point of [
      { x: 0, y: 0 },
      { x: 4000, y: 700 },
    ]) {
      const [across, down, , depth] = [0, 1, 2, 3].map(
        (row) => numbers[row] * point.x * 0.25 + numbers[row + 4] * point.y * 0.25 + numbers[row + 12],
      )
      const wanted = pointOf(lyingOf(edit, LANDSCAPE), point)
      expect(across / depth).toBeCloseTo(wanted.x * 0.25, 6)
      expect(down / depth).toBeCloseTo(wanted.y * 0.25, 6)
    }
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

  it('says how the exposure of masks changes light, though that alone changes nothing', () => {
    expect(settingsOf({ ...start(LANDSCAPE), adjustments: { process: 2 } }, LANDSCAPE).adjustments).toEqual({
      process: 2,
    })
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

type Step = {
  vertical?: number
  horizontal?: number
  straighten?: number
  turn?: number
  mirror?: boolean
  ratio?: string
  drag?: { grip: number[]; by: number[] }
}

/** Does to a draft what a step of the shared cases says. */
function take(draft: Draft, size: Size, step: Step): Draft {
  if (step.vertical !== undefined) return tiltTo(draft, size, 'vertical', step.vertical)
  if (step.horizontal !== undefined) return tiltTo(draft, size, 'horizontal', step.horizontal)
  if (step.straighten !== undefined) return straightenTo(draft, size, step.straighten)
  if (step.turn !== undefined) {
    return Array.from({ length: step.turn }).reduce<Draft>((turned) => turn(turned, 1), draft)
  }
  if (step.mirror) return mirror(draft)
  if (step.ratio !== undefined) return withRatio(draft, size, RATIOS_OF_CASES[step.ratio] ?? 'free')
  const [[gripX = 0, gripY = 0] = [], [x = 0, y = 0] = []] = [step.drag?.grip, step.drag?.by]
  const side = (at: number) => (at < 0 ? -1 : at > 0 ? 1 : 0)
  return gripX === 0 && gripY === 0
    ? moved(draft, size, x, y)
    : dragged(draft, size, { x: side(gripX), y: side(gripY) }, x, y)
}

const RATIOS_OF_CASES: Record<string, Ratio> = { original: 'original', square: 'square', '16:9': '16:9' }

describe('a perspective', () => {
  it.each(crops.drafts.map((entry, index) => ({ ...entry, index })))(
    'is cut as in the apps, case $index',
    ({ width, height, edit, steps, result }) => {
      const size = { width, height }
      const drawn = settingsOf(
        steps.reduce((draft: Draft, step: Step) => take(draft, size, step), draftOf(edit, size)),
        size,
      )
      expect({ ...drawn, crop: undefined, perspective: drawn.perspective ?? {} }).toEqual({
        ...result,
        crop: undefined,
        perspective: result.perspective ?? {},
      })
      for (const side of ['left', 'top', 'width', 'height'] as const) {
        expect(drawn.crop[side]).toBeCloseTo(result.crop[side], 6)
      }
    },
  )

  const tilt = (draft: Draft, size: Size, vertical: number, horizontal = 0) =>
    tiltTo(tiltTo(draft, size, 'vertical', vertical), size, 'horizontal', horizontal)

  it('goes by what the photo shows, however it is turned and mirrored', () => {
    const middle = { x: 1500, y: 2000 }
    for (const flipped of [false, true]) {
      for (const quarters of [0, 1, 2, 3]) {
        let draft = start(LANDSCAPE)
        for (let quarter = 0; quarter < quarters; quarter += 1) draft = turn(draft, 1)
        if (flipped) draft = mirror(draft)
        const frame = turnedSize(LANDSCAPE, draft.quarterTurns)
        const up = tilt(draft, LANDSCAPE, 50)
        expect(tiltOf(up)).toEqual({ vertical: 50, horizontal: 0 })
        const size = ({ x, y }: typeof middle) => enlargement(wayBackOf(up, LANDSCAPE), { x, y })
        // What takes fewer pixels of the photo shows it larger.
        expect(size({ x: frame.width / 2, y: 100 })).toBeLessThan(0.9)
        expect(size({ x: frame.width / 2, y: frame.height - 100 })).toBeGreaterThan(1.1)
        const right = tiltTo(up, LANDSCAPE, 'horizontal', -20)
        expect(tiltOf(right)).toEqual({ vertical: 50, horizontal: -20 })
        expect(tiltOf(turn(right, 1))).toEqual({ vertical: -20, horizontal: -50 })
        expect(tiltOf(mirror(right))).toEqual({ vertical: 50, horizontal: 20 })
      }
    }
  })

  it('is found together with the angle in one go, unless the photo is too small for both', () => {
    const level = { straighten: -2.5, vertical: 30, horizontal: -6 }
    const lying = mirror(turn(start(LANDSCAPE), 1))
    const next = levelled(lying, LANDSCAPE, level)
    expect(next).toEqual(straightenTo(tilt(lying, LANDSCAPE, 30, -6), LANDSCAPE, -2.5))
    const small = { width: 80, height: 65 }
    expect(levelled(start(small), small, level)).toBeUndefined()
  })

  it('goes in whole numbers, stays in range and is left out at zero', () => {
    const draft = start(LANDSCAPE)
    expect(tilt(draft, LANDSCAPE, 12.4, -500).perspective).toEqual({ vertical: 12, horizontal: -100 })
    expect(settingsOf(tilt(draft, LANDSCAPE, 40), LANDSCAPE).perspective).toEqual({ vertical: 40 })
    expect(settingsOf(tilt(tilt(draft, LANDSCAPE, 40), LANDSCAPE, 0), LANDSCAPE)).toEqual(UNEDITED)
  })

  it('stops where a small photo would be cut to less than 64 pixels', () => {
    const small = { width: 72, height: 72 }
    const draft = tilt(start(small), small, 100)
    expect(draft.perspective.vertical).toBeGreaterThan(5)
    expect(draft.perspective.vertical).toBeLessThan(100)
    expectValid(settingsOf(draft, small), small)
  })

  it('leaves the largest crop of the same shape that shows nothing beside the photo', () => {
    // Found by another program from the model of a camera, and then made a thousandth smaller around its middle.
    for (const { width, height, edit } of tilted.pictures.slice(0, 3)) {
      const size = { width: width * 100, height: height * 100 }
      const { crop } = settingsOf(start(size, { ...edit, crop: UNEDITED.crop }), size)
      expect(crop.width * 0.999).toBeCloseTo(edit.crop.width, 4)
      expect(crop.left + crop.width * 0.0005).toBeCloseTo(edit.crop.left, 4)
      expect(crop.top + crop.height * 0.0005).toBeCloseTo(edit.crop.top, 4)
    }
  })

  it.each([LANDSCAPE, PORTRAIT, { width: 23216, height: 2700 }, { width: 301, height: 299 }])(
    'fits a photo of $width x $height at every tilt and angle, where no larger crop does',
    (size) => {
      for (const crop of [UNEDITED.crop, { left: 0.7, top: 0, width: 0.3, height: 0.9 }]) {
        for (const vertical of [-100, -35, 60, 100]) {
          for (const horizontal of [-100, 0, 45]) {
            for (const degrees of [-45, 0, 7]) {
              const turned = straightenTo(mirror(turn(start(size, { crop }), 1)), size, degrees)
              const draft = tilt(turned, size, vertical, horizontal)
              const edit = settingsOf(draft, size)
              expectValid(edit, size)
              const frame = turnedSize(size, draft.quarterTurns)
              const [shape, wanted] = [edit.crop, draft.area].map(({ width, height }) => width / height)
              expect(shape / wanted).toBeCloseTo(1, 6)
              const { width, height } = cropOf(draft, size)
              const isWhole = width / frame.width > draft.area.width - 1e-6
              const back = wayBackOf(draft, size)
              const fits = (left: number, top: number) =>
                [left, left + width * 1.01].every((x) =>
                  [top, top + height * 1.01].every((y) => {
                    const spot = pointOf(back, { x, y })
                    const inFrame = x >= 0 && y >= 0 && x <= frame.width && y <= frame.height
                    return inFrame && spot.x >= 0 && spot.y >= 0 && spot.x <= size.width && spot.y <= size.height
                  }),
                )
              const places = Array.from({ length: 41 }, (_, index) => index / 40)
              const larger = places.some((x) =>
                places.some((y) => fits(x * (frame.width - width), y * (frame.height - height))),
              )
              expect(isWhole || !larger).toBe(true)
            }
          }
        }
      }
    },
  )

  it('keeps a crop that still fits where it is, and moves one no further than it has to', () => {
    const small = { left: 0.4, top: 0.4, width: 0.2, height: 0.2 }
    expect(settingsOf(tilt(start(LANDSCAPE, { crop: small }), LANDSCAPE, 60, 20), LANDSCAPE).crop).toEqual(small)
    const corner = { left: 0, top: 0.8, width: 0.2, height: 0.2 }
    const { crop } = settingsOf(tilt(start(LANDSCAPE, { crop: corner }), LANDSCAPE, 60), LANDSCAPE)
    expect(crop.width).toBeCloseTo(0.2, 9)
    expect(crop.left).toBeGreaterThan(0.05)
    expect(crop.left).toBeLessThan(0.2)
    expect(crop.top).toBeGreaterThan(0.6)
  })

  it('moves the crop by little from one step of a slider to the next', () => {
    for (const crop of [UNEDITED.crop, { left: 0, top: 0.1, width: 0.5, height: 0.9 }]) {
      let before = cropOf(tilt(start(LANDSCAPE, { crop }), LANDSCAPE, -100, 30), LANDSCAPE)
      for (let vertical = -99; vertical <= 100; vertical += 1) {
        const after = cropOf(tilt(start(LANDSCAPE, { crop }), LANDSCAPE, vertical, 30), LANDSCAPE)
        for (const side of ['left', 'top', 'width', 'height'] as const) {
          expect(Math.abs(after[side] - before[side])).toBeLessThan(40)
        }
        before = after
      }
    }
  })

  it('leaves the crop where it is drawn, which is what is saved and opened again', () => {
    const draft = straightenTo(tilt(start(LANDSCAPE), LANDSCAPE, 100, -80), LANDSCAPE, 6)
    for (const [x, y] of [
      [900, -700],
      [-5000, 5000],
      [40, 3000],
    ] as const) {
      for (const ratio of ['free', '3:2'] as const) {
        const from = withRatio(draft, LANDSCAPE, ratio)
        for (const made of [
          moved(dragged(from, LANDSCAPE, { x: 1, y: 1 }, -600, -500), LANDSCAPE, x, y),
          dragged(from, LANDSCAPE, { x: -1, y: 0 }, x, y),
          dragged(from, LANDSCAPE, { x: 1, y: -1 }, x, y),
        ]) {
          const edit = settingsOf(made, LANDSCAPE)
          expectValid(edit, LANDSCAPE)
          const again = settingsOf(draftOf(edit, LANDSCAPE), LANDSCAPE)
          expect(sameEdit(again, edit)).toBe(true)
          expect(pixelsOf(again.crop, LANDSCAPE)).toEqual(pixelsOf(edit.crop, LANDSCAPE))
        }
      }
    }
  })

  it('is part of what makes two edits the same, an empty one is none', () => {
    const edit = { ...UNEDITED, perspective: { vertical: 20 } }
    expect(sameEdit(edit, UNEDITED)).toBe(false)
    expect(sameEdit(edit, { ...UNEDITED, perspective: { vertical: 20, horizontal: 0 } })).toBe(true)
    expect(sameEdit({ ...UNEDITED, perspective: {} }, UNEDITED)).toBe(true)
  })

  it('says how much larger its largest part shows', () => {
    const draft = tilt(start(LANDSCAPE), LANDSCAPE, 100)
    const most = mostEnlarged(draft, LANDSCAPE, cropOf(draft, LANDSCAPE))
    expect(most).toBeGreaterThan(1.3)
    expect(most).toBeLessThan(2)
    expect(mostEnlarged(start(LANDSCAPE), LANDSCAPE, cropOf(start(LANDSCAPE), LANDSCAPE))).toBe(1)
  })
})

describe('an edit of a later version', () => {
  it('is told by a field this one does not know, wherever it is', () => {
    const known: PhotoEdit = {
      ...UNEDITED,
      perspective: { vertical: 5 },
      adjustments: { exposure: 1, vignette: { amount: 5 }, look: { name: 'golden', strength: 50 } },
      masks: [{ gradient: { from: [0, 0], to: [0, 1] } }, { subject: { map: '0a'.repeat(32) } }],
      retouch: [SPOT],
      eyes: [EYE],
    }
    expect(isKnown(known)).toBe(true)
    expect(isKnown(UNEDITED)).toBe(true)
    expect(isKnown({ ...known, raw: 0 }) && isKnown({ ...known, raw: 1 })).toBe(true)
    const later: object[] = [
      { ...known, lens: 1 },
      { ...known, raw: 2 },
      { ...known, perspective: { vertical: 5, turn: 1 } },
      { ...known, adjustments: { glow: 5 } },
      { ...known, adjustments: { vignette: { amount: 5, colour: 1 } } },
      { ...known, masks: [{ subject: { map: '0a'.repeat(32), sharp: true } }] },
      { ...known, retouch: [{ ...SPOT, softness: 5 }] },
      { ...known, eyes: [{ ...EYE, animal: true }] },
      { ...known, eyes: [{ at: [0.4, 0.3], radius: 0.01 }] },
      { ...known, eyes: [{ ...EYE, radius: 0.06 }] },
      { ...known, eyes: Array.from({ length: 101 }, () => EYE) },
    ]
    expect(later.filter((edit) => isKnown({ ...UNEDITED, ...edit }))).toEqual([])
  })

  it('keeps that it starts from the light, which makes it another one', () => {
    const lit = { ...UNEDITED, raw: 1, adjustments: { temperature: 20 } }
    expect(settingsOf(draftOf(lit, LANDSCAPE), LANDSCAPE)).toEqual(lit)
    expect(sameEdit(lit, { ...lit, raw: undefined })).toBe(false)
    expect(sameEdit({ ...lit, raw: 0 }, { ...lit, raw: undefined })).toBe(true)
    expect(settingsOf(draftOf({ ...lit, raw: 0 }, LANDSCAPE), LANDSCAPE)).not.toHaveProperty('raw')
  })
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

describe('spots', () => {
  it('stay where they are in the photo when it is turned, straightened and cropped', () => {
    const draft = straightenTo(mirror(turn(start(LANDSCAPE, { retouch: [SPOT] }), 1)), PORTRAIT, 3)
    expect(settingsOf(moved(draft, LANDSCAPE, 5, 5), LANDSCAPE).retouch).toEqual([SPOT])
  })

  it('are part of what makes two edits the same, but not of their light and colour', () => {
    const edit = { ...UNEDITED, retouch: [SPOT] }
    expect([sameEdit(edit, UNEDITED), sameEdit(edit, { ...edit, retouch: [{ ...SPOT, copies: false }] })]).toEqual([
      false,
      true,
    ])
    expect(isPlain(edit)).toBe(true)
    const none = settingsOf(start(LANDSCAPE, { retouch: [] }), LANDSCAPE)
    expect('retouch' in none).toBe(false)
  })
})

describe('red eyes', () => {
  it('stay where they are in the photo when it is turned, straightened and cropped', () => {
    const draft = straightenTo(mirror(turn(start(LANDSCAPE, { eyes: [EYE] }), 1)), PORTRAIT, 3)
    expect(settingsOf(moved(draft, LANDSCAPE, 5, 5), LANDSCAPE).eyes).toEqual([EYE])
  })

  it('are part of what makes two edits the same, but not of their light and colour', () => {
    const edit = { ...UNEDITED, eyes: [EYE] }
    const { least, radius, at } = EYE
    expect(sameEdit(edit, UNEDITED)).toBe(false)
    expect(sameEdit(edit, { ...edit, eyes: [{ ...EYE, least: 3 }] })).toBe(false)
    expect(sameEdit(edit, { ...edit, eyes: [{ least, radius, at }] })).toBe(true)
    expect(isPlain(edit)).toBe(true)
    expect('eyes' in settingsOf(start(LANDSCAPE, { eyes: [] }), LANDSCAPE)).toBe(false)
  })
})

describe('masks', () => {
  const masks = [{ gradient: { from: [0.1, 0.2], to: [0.1, 0.6] }, adjustments: { exposure: 1 } }]

  it('stay where they are in the photo when it is turned, straightened and cropped', () => {
    const draft = straightenTo(mirror(turn(start(LANDSCAPE, { masks }), 1)), PORTRAIT, 3)
    expect(settingsOf(moved(draft, LANDSCAPE, 5, 5), LANDSCAPE).masks).toEqual(masks)
  })

  it('are part of what makes two edits the same, and left out when there are none', () => {
    const edit = { ...UNEDITED, masks }
    expect([sameEdit(edit, UNEDITED), sameEdit(edit, { ...edit })]).toEqual([false, true])
    const none = settingsOf(start(LANDSCAPE, { masks: [] }), LANDSCAPE)
    expect('masks' in none).toBe(false)
    expect(sameEdit(none, UNEDITED)).toBe(true)
  })

  it('change light and colour as soon as one has an amount', () => {
    expect(isPlain({ masks })).toBe(false)
    expect(isPlain({ masks: [{ gradient: masks[0].gradient }] })).toBe(true)
    expect(isPlain({ adjustments: { exposure: 1 } })).toBe(false)
    expect(isPlain({ adjustments: { sharpness: { amount: 40 }, noise: 20, colorNoise: 5 } })).toBe(true)
  })
})
