import { describe, expect, it } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'

import {
  activeMasks,
  areMasks,
  isAround,
  joinedAs,
  JOININGS,
  joiningOf,
  MAX_MASKS,
  MAX_PARTS,
  sameMasks,
  shapeAt,
  tidyMask,
  withMask,
  withShape,
} from './masks'

const circle = { centre: [0.5, 0.3], radii: [0.2, 0.1], feather: 50 }
const gradient = { from: [0, 0], to: [0, 0.5] }
const subject = { map: '0a'.repeat(32) }
const sky = { map: '5b'.repeat(32), kind: 'sky' } as const
const stroke = { radius: 0.05, softness: 50, points: [[0.1, 0.1]] }

describe('a mask', () => {
  it('is kept without what is neutral', () => {
    const mask: Mask = {
      adjustments: { exposure: 0, contrast: -5 },
      inverted: false,
      strokes: [],
      circle: { ...circle, angle: 0 },
    }
    expect(tidyMask(mask)).toEqual({ circle, adjustments: { contrast: -5 } })
    expect(tidyMask({ gradient, adjustments: { tint: 0 } })).toEqual({ gradient })
    const strokes = [stroke, { ...stroke, erases: true }]
    expect(tidyMask({ strokes: [{ ...stroke, erases: false }, strokes[1]] })).toEqual({ strokes })
  })

  it('is the same however it is written', () => {
    const masks: Mask[] = [{ circle, inverted: true, adjustments: { exposure: 1 } }, { gradient }]
    const written: Mask[] = [
      { adjustments: { contrast: 0, exposure: 1 }, inverted: true, circle: { ...circle, angle: 0 } },
      { inverted: false, gradient },
    ]
    expect(sameMasks(masks, written)).toBe(true)
    expect(sameMasks(undefined, [])).toBe(true)
    expect(sameMasks([{ subject }], [{ subject: { map: '0b'.repeat(32) } }])).toBe(false)
    expect(sameMasks([{ subject }], [{ subject: { ...subject, kind: 'subject' } }])).toBe(true)
    expect(sameMasks([{ subject }], [{ subject: { ...subject, kind: 'sky' } }])).toBe(false)
    expect(sameMasks([{ subject }], [{ subject: { ...subject, kind: 'person' } }])).toBe(false)
    expect(sameMasks(masks, masks.toReversed())).toBe(false)
    expect(sameMasks(masks, masks.slice(0, 1))).toBe(false)
    expect(sameMasks([{ gradient }], [{ gradient, brightness: { low: 0, high: 50 } }])).toBe(false)
    const color = { red: 8.6, yellow: 12.1, tolerance: 30 }
    expect(sameMasks([{ gradient }], [{ gradient, color }])).toBe(false)
    expect(sameMasks([{ gradient, color }], [{ color: { ...color, tolerance: 31 }, gradient }])).toBe(false)
    expect(sameMasks([{ gradient, color }], [{ gradient, color: { ...color, inverted: false } }])).toBe(true)
    expect(sameMasks([{ gradient, color }], [{ gradient, color: { ...color, inverted: true } }])).toBe(false)
  })

  it('is the same with the same parts in the same order', () => {
    const [one, other] = [{ circle }, { strokes: [stroke], subtracts: true }]
    const parts = (...parts: NonNullable<Mask['parts']>): Mask[] => [{ gradient, parts }]
    expect(sameMasks([{ gradient }], parts())).toBe(true)
    expect(sameMasks(parts(one, other), parts({ ...one, subtracts: false, inverted: false }, other))).toBe(true)
    expect(sameMasks(parts(one, other), parts(other, one))).toBe(false)
    expect(sameMasks(parts(one), parts({ ...one, subtracts: true }))).toBe(false)
    expect(sameMasks([{ gradient }], parts(one))).toBe(false)
  })

  it('does something only with an amount', () => {
    const active: Mask = { gradient, adjustments: { dehaze: 5 } }
    expect(activeMasks([{ circle, inverted: true }, active, { circle, adjustments: { tint: 0 } }])).toEqual([active])
    expect(activeMasks()).toEqual([])
  })

  it('adds to what the photo has, which goes no further than its slider', () => {
    const photo = { exposure: 4, contrast: -80, vignette: { amount: 5 } }
    expect(withMask(photo, { circle, adjustments: { exposure: 3, contrast: -40, clarity: 10 } })).toMatchObject({
      exposure: 5,
      contrast: -100,
      clarity: 10,
      vignette: { amount: 5 },
    })
  })
})

describe('the shapes of a mask', () => {
  const part = { circle, subtracts: true }
  const mask: Mask = { gradient, inverted: true, parts: [part], adjustments: { exposure: 1 } }

  it('are its own and then its parts', () => {
    expect(shapeAt(mask, 0)).toMatchObject({ gradient, inverted: true })
    expect(shapeAt(mask, 1)).toBe(part)
    expect(shapeAt(mask, 2)).toBeUndefined()
  })

  it('take the place of another or follow the last, and leave the rest', () => {
    const strokes = [stroke]
    expect(tidyMask(withShape(mask, 0, { strokes }))).toEqual({
      ...mask,
      gradient: undefined,
      inverted: undefined,
      strokes,
    })
    expect(tidyMask(withShape(mask, 0, { subject }))).toMatchObject({ subject, parts: [part] })
    expect(tidyMask(withShape({ subject }, 0, { circle }))).toEqual({ circle })
    expect(tidyMask(withShape(mask, 1, { strokes }))).toEqual({ ...mask, parts: [{ strokes }] })
    expect(tidyMask(withShape(mask, 2, { strokes }))).toEqual({ ...mask, parts: [part, { strokes }] })
    expect(tidyMask(withShape({ gradient }, 1, part))).toEqual({ gradient, parts: [part] })
  })

  it('do one of three things to those before them', () => {
    for (const joining of JOININGS) {
      expect(joiningOf(joinedAs({ circle, inverted: true }, joining))).toBe(joining)
      expect(isAround(joinedAs({ circle, inverted: true }, joining))).toBe(false)
    }
    expect(joiningOf({ circle, inverted: true })).toBe('add')
    expect(isAround({ circle, inverted: true })).toBe(true)
  })
})

describe('masks this version knows', () => {
  const full: Mask = {
    circle: { ...circle, angle: -30 },
    strokes: [{ ...stroke, erases: true }],
    inverted: true,
    parts: [
      { gradient, subtracts: true, inverted: true },
      { circle, strokes: [stroke] },
    ],
    brightness: { low: 20, high: 80, inverted: true },
    color: { red: -100, yellow: 100, tolerance: 0, inverted: true },
    adjustments: { exposure: -5, dehaze: 100 },
  }

  it('are all that it could have made, and strokes', () => {
    expect(areMasks([])).toBe(true)
    expect(areMasks([full, { gradient }, { strokes: [stroke] }])).toBe(true)
    expect(
      areMasks([
        { subject, strokes: [stroke] },
        { gradient, parts: [{ subject, subtracts: true }] },
      ]),
    ).toBe(true)
    expect(areMasks([{ subject }, { circle, parts: [{ subject: sky, inverted: true }] }, { subject: sky }])).toBe(true)
    expect(areMasks([{ subject }, { subject: { map: '0b'.repeat(32) } }])).toBe(true)
    expect(areMasks(['0b', '0c'].map((map) => ({ subject: { map: map.repeat(32), kind: 'person' } })))).toBe(true)
    expect(areMasks([{ subject: sky }, { subject: { ...subject, kind: 'everyone' }, inverted: true }])).toBe(true)
    expect(areMasks(Array.from({ length: MAX_MASKS }, () => full))).toBe(true)
  })

  it.each<[string, object[]]>([
    ['too many', Array.from({ length: MAX_MASKS + 1 }, () => full)],
    ['no shape', [{ adjustments: { exposure: 1 } }]],
    ['no strokes', [{ strokes: [] }]],
    ['two shapes', [{ circle, gradient }]],
    ['a shape of a later version', [{ star: { centre: circle.centre } }]],
    ['such a shape as a part', [{ circle, parts: [{ star: { centre: circle.centre } }] }]],
    ['a subject beside a shape', [{ circle, subject }]],
    ['a subject without a map', [{ subject: {} }]],
    ['a map with another name', [{ subject: { map: '0A'.repeat(32) } }]],
    ['a field more in a subject', [{ subject: { ...subject, kind: 'dog' } }]],
    ['three maps', [{ subject }, { subject: sky }, { subject: { map: '0b'.repeat(32) } }]],
    ['two subjects in one mask', [{ subject, parts: [{ subject: sky }] }]],
    [
      'two persons in one mask',
      [{ subject: { ...subject, kind: 'person' }, parts: [{ subject: { map: '0b'.repeat(32), kind: 'person' } }] }],
    ],
    ['one map as two subjects in one mask', [{ subject, parts: [{ subject: { ...subject, kind: 'sky' } }] }]],
    ['a field more', [{ ...full, name: 'Sky' }]],
    ['a field more in a circle', [{ circle: { ...circle, corners: 4 } }]],
    ['an amount more', [{ gradient, adjustments: { grain: 5 } }]],
    ['an amount too large', [{ gradient, adjustments: { exposure: 6 } }]],
    ['a circle without a feather', [{ circle: { centre: circle.centre, radii: circle.radii } }]],
    ['a place of three', [{ gradient: { from: [0, 0, 0], to: [0, 1] } }]],
    ['a place too far away', [{ gradient: { from: [0, 0], to: [0, 9] } }]],
    ['a stroke without points', [{ strokes: [{ ...stroke, points: [] }] }]],
    ['too many points', [{ strokes: [{ ...stroke, points: Array.from({ length: 3001 }, () => [0, 0]) }] }]],
    ['a range that is none', [{ gradient, brightness: { low: 'dark', high: 80 } }]],
    ['a colour that is none', [{ gradient, color: { red: 101, yellow: 0, tolerance: 30 } }]],
    ['too many parts', [{ circle, parts: Array.from({ length: MAX_PARTS + 1 }, () => ({ circle })) }]],
    [
      'too many shapes',
      Array.from({ length: 4 }, () => ({ circle, parts: Array.from({ length: 6 }, () => ({ circle })) })),
    ],
    ['a part without a shape', [{ circle, parts: [{ inverted: true }] }]],
    ['a part of two shapes', [{ circle, parts: [{ circle, gradient }] }]],
    ['a field more in a part', [{ circle, parts: [{ circle, grows: true }] }]],
    ['parts but no shape of its own', [{ parts: [{ circle }] }]],
    [
      'too many points in a part',
      [{ circle, parts: [{ strokes: [{ ...stroke, points: Array.from({ length: 3001 }, () => [0, 0]) }] }] }],
    ],
    ['a range that is inverted by a number', [{ gradient, brightness: { low: 0, high: 80, inverted: 1 } }]],
    ['a colour without a tolerance', [{ gradient, color: { red: 0, yellow: 0 } }]],
  ])('are not those with %s', (_, masks) => {
    expect(areMasks(masks)).toBe(false)
  })
})
