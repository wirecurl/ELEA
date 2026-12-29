import { describe, expect, it } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'

import { activeMasks, areMasks, MAX_MASKS, sameMasks, tidyMask, withMask } from './masks'

const circle = { centre: [0.5, 0.3], radii: [0.2, 0.1], feather: 50 }
const gradient = { from: [0, 0], to: [0, 0.5] }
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
    expect(sameMasks(masks, masks.toReversed())).toBe(false)
    expect(sameMasks(masks, masks.slice(0, 1))).toBe(false)
    expect(sameMasks([{ gradient }], [{ gradient, brightness: { low: 0, high: 50 } }])).toBe(false)
    const color = { red: 8.6, yellow: 12.1, tolerance: 30 }
    expect(sameMasks([{ gradient }], [{ gradient, color }])).toBe(false)
    expect(sameMasks([{ gradient, color }], [{ color: { ...color, tolerance: 31 }, gradient }])).toBe(false)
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

describe('masks this version knows', () => {
  const full: Mask = {
    circle: { ...circle, angle: -30 },
    strokes: [{ ...stroke, erases: true }],
    inverted: true,
    brightness: { low: 20, high: 80 },
    color: { red: -100, yellow: 100, tolerance: 0 },
    adjustments: { exposure: -5, dehaze: 100 },
  }

  it('are all that it could have made, and strokes', () => {
    expect(areMasks([])).toBe(true)
    expect(areMasks([full, { gradient }, { strokes: [stroke] }])).toBe(true)
    expect(areMasks(Array.from({ length: MAX_MASKS }, () => full))).toBe(true)
  })

  it.each<[string, object[]]>([
    ['too many', Array.from({ length: MAX_MASKS + 1 }, () => full)],
    ['no shape', [{ adjustments: { exposure: 1 } }]],
    ['no strokes', [{ strokes: [] }]],
    ['two shapes', [{ circle, gradient }]],
    ['a shape of a later version', [{ subject: {} }]],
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
    ['a colour without a tolerance', [{ gradient, color: { red: 0, yellow: 0 } }]],
  ])('are not those with %s', (_, masks) => {
    expect(areMasks(masks)).toBe(false)
  })
})
