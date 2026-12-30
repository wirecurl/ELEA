import { describe, expect, it } from 'vitest'

import { isEditStyle } from './adjustments'
import { laidExactlyOn, laidOn, ownOf, resultOf, sameStyle, styleIn, tidyStyle, withOwnChange } from './edit-style'

const dusk = { look: { name: 'dusk', strength: 100 } }
const own = { contrast: 10 }
const style = laidOn(own, { adjustments: dusk }, { exposure: 0.8, contrast: 10, look: { name: 'dusk', strength: 70 } })

describe('a style on a photo', () => {
  it('leads from what the user made to all of it', () => {
    expect(resultOf({ ...style, strength: 0 })).toEqual(own)
    expect(resultOf(style)).toEqual(style.fitted)
    expect(resultOf({ ...style, strength: 50 })).toEqual({
      exposure: 0.4,
      contrast: 10,
      look: { name: 'dusk', strength: 35 },
    })
  })

  it('can be laid on exactly', () => {
    expect(laidExactlyOn(own, { adjustments: dusk })).toEqual({
      adjustments: dusk,
      exact: true,
      strength: 100,
      own,
      fitted: { ...own, ...dusk },
    })
  })

  it('leaves what is changed by hand under it as it is, at every strength', () => {
    const half = { ...style, strength: 50 }
    const before = resultOf(half)
    const changed = withOwnChange(half, before, { ...before, exposure: 1, tint: 5 })
    expect(resultOf(changed)).toEqual({ ...before, exposure: 1, tint: 5 })
    for (const strength of [0, 20, 100])
      expect(resultOf({ ...changed, strength })).toMatchObject({ exposure: 1, contrast: 10, tint: 5 })
    expect(changed.own).toEqual({ exposure: 1, contrast: 10, tint: 5 })
  })

  it('is told from another whatever is neutral in it', () => {
    expect(sameStyle(style, { ...style, exact: false, name: null, own: { contrast: 10, tint: 0 } })).toBe(true)
    expect(sameStyle(style, { ...style, strength: 90 })).toBe(false)
    expect(sameStyle(style, undefined)).toBe(false)
    expect(sameStyle(undefined, undefined)).toBe(true)
  })

  it('may only say how the exposure of masks changes light', () => {
    expect(tidyStyle({ strength: 50, own: { process: 2 }, fitted: {} })).toEqual({ strength: 50, own: { process: 2 } })
  })
})

describe('the style of an edit that keeps none', () => {
  const adjustments = { exposure: 1, look: { name: 'mist', strength: 40 } }

  it('is its look, laid on exactly', () => {
    const found = styleIn(adjustments)
    expect(found).toMatchObject({ adjustments: { look: { name: 'mist', strength: 100 } }, exact: true, strength: 40 })
    expect(found && resultOf(found)).toEqual(adjustments)
    expect(ownOf(adjustments)).toEqual({ exposure: 1 })
  })

  it('is none without a look', () => {
    expect(styleIn({ exposure: 1 })).toBeUndefined()
    expect(styleIn(undefined, null)).toBeUndefined()
    expect(ownOf({ exposure: 1 }, null)).toEqual({ exposure: 1 })
  })

  it('is not looked for beside one', () => {
    expect(styleIn(adjustments, style)).toBe(style)
    expect(ownOf(adjustments, style)).toEqual(own)
  })
})

it('tells a style from anything else', () => {
  expect(isEditStyle({ strength: 50 })).toBe(true)
  expect(isEditStyle(JSON.parse(JSON.stringify(style)))).toBe(true)
  for (const wrong of [
    null,
    {},
    { strength: 101 },
    { strength: '50' },
    { strength: 50, own: { exposure: 9 } },
    { strength: 50, exact: 1 },
    { strength: 50, name: 5 },
    { strength: 50, other: 1 },
  ])
    expect(isEditStyle(wrong), JSON.stringify(wrong)).toBe(false)
})
