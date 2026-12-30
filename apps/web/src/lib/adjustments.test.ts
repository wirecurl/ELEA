import { describe, expect, it } from 'vitest'

import cases from '../../../../crates/protocol/style-cases.json'
import ways from '../../../../crates/protocol/towards-cases.json'
import {
  atStrength,
  detailOf,
  isAdjustments,
  isNeutral,
  sameAdjustments,
  styled,
  tidy,
  towards,
  withChanges,
} from './adjustments'

describe('settings', () => {
  it('leave out what is neutral', () => {
    const straight = [
      { x: 0, y: 0 },
      { x: 255, y: 255 },
    ]
    const neutral = {
      exposure: 0,
      contrast: -0,
      clarity: 0,
      noise: 0,
      colorNoise: 0,
      sharpness: { amount: 0, radius: 1, protection: 30 },
      vignette: { amount: 0, midpoint: 50, feather: 50, roundness: 0 },
      grain: { amount: 0, size: 25, roughness: 50 },
      curves: { master: straight, red: [] },
      ranges: { red: { hue: 0 } },
      grading: { shadows: { hue: 0, saturation: 0 }, blending: 50, balance: 0 },
    }
    expect(tidy(neutral)).toEqual({})
    expect(isNeutral(neutral)).toBe(true)
    expect(isNeutral(undefined)).toBe(true)
    const dragged = { curves: { red: [straight[0], { x: 100, y: 100 }, straight[1]] } }
    expect(tidy(dragged)).toEqual(dragged)
    // Level outside its points, so it does something.
    for (const [from, to] of [
      [30, 255],
      [0, 200],
    ]) {
      const shorter = {
        curves: {
          master: [
            { x: from, y: from },
            { x: to, y: to },
          ],
        },
      }
      expect(tidy(shorter)).toEqual(shorter)
      expect(sameAdjustments(shorter, undefined)).toBe(false)
    }
    expect(tidy({ ...neutral, grading: { shadows: { hue: 40 }, blending: 0 } })).toEqual({
      grading: { shadows: { hue: 40 }, blending: 0 },
    })
    // It is dragged over 0 and back, and its shape stays.
    expect(tidy({ vignette: { amount: 0, midpoint: 0, feather: 50 } })).toEqual({ vignette: { midpoint: 0 } })
    expect(tidy({ grain: { amount: 0, size: 0, roughness: 50 } })).toEqual({ grain: { size: 0 } })
    expect(tidy({ sharpness: { amount: 0, radius: 2, protection: 0 } })).toEqual({
      sharpness: { radius: 2, protection: 0 },
    })
  })

  it('are the same whatever the order of their fields', () => {
    expect(sameAdjustments({ tint: 1, exposure: 2 }, { exposure: 2, tint: 1, contrast: 0 })).toBe(true)
    expect(sameAdjustments({ tint: 1 }, { tint: 1.5 })).toBe(false)
    expect(sameAdjustments(undefined, {})).toBe(true)
    expect(sameAdjustments({ look: { name: 'deep', strength: 0 } }, {})).toBe(false)
    expect(sameAdjustments({ exposure: 1, process: 2 }, { process: 2, exposure: 1 })).toBe(true)
    expect(sameAdjustments({ exposure: 1, process: 2 }, { exposure: 1 })).toBe(false)
  })

  it('change nothing with a word on how exposure changes light, which stays for the masks', () => {
    expect(isNeutral({ process: 2 })).toBe(true)
    expect(tidy({ process: 2, exposure: 0 })).toEqual({ process: 2 })
  })

  it('are told from anything else', () => {
    const ends = [
      { x: 0, y: 5 },
      { x: 255, y: 250 },
    ]
    const everything = {
      exposure: -5,
      process: 2,
      evenLight: 100,
      saturation: 100,
      texture: -100,
      clarity: 100,
      dehaze: -3,
      noise: 100,
      colorNoise: 0.5,
      sharpness: { amount: 100, radius: 0.5, protection: 0 },
      vignette: { amount: -100, midpoint: 0, feather: 100, roundness: -100 },
      grain: { amount: 100, size: 0, roughness: 100 },
      curves: { master: ends },
      ranges: { aqua: { hue: -100, luminance: 3 } },
      grading: { shadows: { hue: 360, saturation: 100 }, blending: 0, balance: -100 },
      look: { name: 'deep', strength: 0 },
    }
    expect(isAdjustments({})).toBe(true)
    expect(isAdjustments(everything)).toBe(true)
    for (const wrong of [
      null,
      [],
      'deep',
      { exposure: 5.1 },
      { exposure: 1, process: 1 },
      { exposure: 1, process: 3 },
      { evenLight: -1 },
      { contrast: '20' },
      { dehaze: 101 },
      { noise: -1 },
      { colorNoise: 101 },
      { sharpness: { amount: -1 } },
      { sharpness: { amount: 20, radius: 0.4 } },
      { sharpness: { amount: 20, radius: 3.1 } },
      { sharpness: { amount: 20, protection: 101 } },
      { sharpness: { amount: 20, detail: 5 } },
      { sharpness: 20 },
      { vignette: { amount: 20, midpoint: -1 } },
      { vignette: { amount: 20, feather: Infinity } },
      { vignette: { style: 1 } },
      { vignette: -20 },
      { grain: { amount: -1 } },
      { grain: { amount: 20, size: 101 } },
      { grain: { amount: 20, roughness: NaN } },
      { grain: { seed: 1 } },
      { grain: 20 },
      { contrast: NaN },
      { toString: 1 },
      { ranges: { pink: {} } },
      { grading: { shadows: { saturation: -1 } } },
      { curves: { red: ends.slice(1) } },
      { curves: { red: ends.toReversed() } },
      { curves: { red: [{ x: 0 }, { x: 255, y: 255 }] } },
      { look: { name: 'deep' } },
      { look: null },
    ])
      expect(isAdjustments(wrong), JSON.stringify(wrong)).toBe(false)
  })

  it('are all there at full strength and gone without', () => {
    const settings = {
      exposure: 1,
      process: 2,
      dehaze: 20,
      noise: 60,
      sharpness: { amount: 50, radius: 2 },
      vignette: { amount: -40, midpoint: 20 },
      grain: { amount: 30, size: 80 },
      curves: {
        red: [
          { x: 0, y: 20 },
          { x: 255, y: 255 },
        ],
      },
    }
    expect(atStrength(settings, 100)).toEqual(settings)
    expect(atStrength(settings, 0)).toEqual({})
    expect(atStrength(settings, 50)).toMatchObject({
      exposure: 0.5,
      process: 2,
      dehaze: 10,
      noise: 30,
      sharpness: { amount: 25, radius: 2 },
      vignette: { amount: -20, midpoint: 20 },
      grain: { amount: 15, size: 80 },
    })
  })
})

describe('noise reduction and sharpness', () => {
  it('are nothing without an amount, and have the usual shape where none is said', () => {
    expect(detailOf({ exposure: 1, texture: 50, sharpness: { radius: 2, protection: 0 } })).toBeUndefined()
    expect(detailOf({ colorNoise: 5 })).toEqual({
      sharpness: 0,
      radius: 1,
      protection: 30,
      noise: 0,
      colorNoise: 5,
    })
    expect(detailOf({ noise: 7, sharpness: { amount: 40, protection: 0 } })).toEqual({
      sharpness: 40,
      radius: 1,
      protection: 0,
      noise: 7,
      colorNoise: 0,
    })
  })
})

describe('a style', () => {
  it.each(cases)('goes over a photo as on the server: $name', ({ settings, current, result }) => {
    expect(styled(settings, current)).toEqual(result)
  })
})

describe('the way to a style', () => {
  it.each(ways)('is that of the server: $name', ({ own, fitted, strength, result }) => {
    expect(towards(own, fitted, strength)).toEqual(result)
  })
})

describe('changes', () => {
  it('go over to other settings one by one', () => {
    const line = (from: number) => [
      { x: 0, y: from },
      { x: 255, y: 255 },
    ]
    const before = {
      exposure: 1,
      contrast: 10,
      sharpness: { amount: 20, radius: 2 },
      vignette: { amount: -20 },
      grain: { amount: 10, size: 40 },
      curves: { red: line(5), blue: line(7) },
      ranges: { red: { hue: 5, saturation: 5 } },
      grading: { shadows: { hue: 200, saturation: 20 }, balance: 5 },
    }
    const after = {
      exposure: 1,
      tint: 4,
      clarity: 6,
      noise: 15,
      sharpness: { amount: 20, protection: 10 },
      vignette: { amount: -20, feather: 80 },
      grain: { amount: 10, roughness: 0 },
      curves: { red: line(5), blue: line(9) },
      ranges: { red: { hue: 5, saturation: 9 } },
      grading: { shadows: { hue: 200, saturation: 30 }, balance: 5, blending: 70 },
    }
    expect(withChanges({}, before, after)).toEqual({
      tint: 4,
      clarity: 6,
      noise: 15,
      sharpness: { protection: 10 },
      vignette: { feather: 80 },
      grain: { roughness: 0 },
      curves: { blue: line(9) },
      ranges: { red: { saturation: 9 } },
      grading: { shadows: { hue: 200, saturation: 30 }, blending: 70 },
    })
    expect(withChanges({ contrast: 3, vibrance: 2 }, before, after)).toMatchObject({ tint: 4, vibrance: 2 })
    expect(withChanges({ contrast: 3 }, before, after).contrast).toBeUndefined()
    expect(withChanges({ vignette: { amount: 5 } }, before, after).vignette).toEqual({ amount: 5, feather: 80 })
    expect(withChanges({ grain: { amount: 5, size: 60 } }, before, after).grain).toEqual({ amount: 5, roughness: 0 })
    expect(withChanges({ sharpness: { amount: 5, radius: 3 } }, before, after).sharpness).toEqual({
      amount: 5,
      protection: 10,
    })
    expect(withChanges({ contrast: 3 }, before, { ...before, tint: 0 })).toEqual({ contrast: 3 })
  })

  it('take an exposure over with the way it changes light', () => {
    const newer = { exposure: 3, process: 2 }
    const older = { exposure: 1 }
    expect(withChanges(older, newer, { ...newer, tint: 4 })).toEqual({ ...older, tint: 4 })
    expect(withChanges(older, { exposure: 2 }, newer)).toEqual(newer)
    expect(withChanges(newer, newer, older)).toEqual(older)
  })
})
