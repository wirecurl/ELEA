import { describe, expect, it } from 'vitest'

import cases from '../../../../crates/protocol/style-cases.json'
import { atStrength, isAdjustments, isNeutral, sameAdjustments, styled, tidy } from './adjustments'

describe('settings', () => {
  it('leave out what is neutral', () => {
    const straight = [
      { x: 0, y: 0 },
      { x: 255, y: 255 },
    ]
    const neutral = {
      exposure: 0,
      contrast: -0,
      curves: { master: straight, red: [] },
      ranges: { red: { hue: 0 } },
      grading: { shadows: { hue: 0, saturation: 0 }, blending: 50, balance: 0 },
    }
    expect(tidy(neutral)).toEqual({})
    expect(isNeutral(neutral)).toBe(true)
    expect(isNeutral(undefined)).toBe(true)
    const dragged = { curves: { red: [straight[0], { x: 100, y: 100 }, straight[1]] } }
    expect(tidy(dragged)).toEqual(dragged)
    expect(tidy({ ...neutral, grading: { shadows: { hue: 40 }, blending: 0 } })).toEqual({
      grading: { shadows: { hue: 40 }, blending: 0 },
    })
  })

  it('are the same whatever the order of their fields', () => {
    expect(sameAdjustments({ tint: 1, exposure: 2 }, { exposure: 2, tint: 1, contrast: 0 })).toBe(true)
    expect(sameAdjustments({ tint: 1 }, { tint: 1.5 })).toBe(false)
    expect(sameAdjustments(undefined, {})).toBe(true)
    expect(sameAdjustments({ look: { name: 'deep', strength: 0 } }, {})).toBe(false)
  })

  it('are told from anything else', () => {
    const ends = [
      { x: 0, y: 5 },
      { x: 255, y: 250 },
    ]
    const everything = {
      exposure: -5,
      saturation: 100,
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
      { contrast: '20' },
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
      curves: {
        red: [
          { x: 0, y: 20 },
          { x: 255, y: 255 },
        ],
      },
    }
    expect(atStrength(settings, 100)).toEqual(settings)
    expect(atStrength(settings, 0)).toEqual({})
  })
})

describe('a style', () => {
  it.each(cases)('goes over a photo as on the server: $name', ({ settings, strength, current, result }) => {
    expect(styled(settings, strength, current)).toEqual(result)
  })
})
