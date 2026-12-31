import { describe, expect, it } from 'vitest'

import type { EditStyle, PhotoEdit } from '@/lib/api/schema.gen'

import cases from '../../../../crates/color/base-cases.json'
import { acting, actingOn, asks, asksForLight, asPreset, baseAfter, carried, laid, settledBase, slider } from './base'
import { resultOf, tidyStyle } from './edit-style'

/** Without the last digits, in which Rust and JavaScript need not agree. */
const rounded = (value: unknown): unknown =>
  JSON.parse(JSON.stringify(value), (_, part: unknown) =>
    typeof part === 'number' ? Math.round(part * 1e6) / 1e6 + 0 : part,
  )

interface Case {
  edit: PhotoEdit
  style: EditStyle | null
  asks: boolean
  carried: PhotoEdit
  carried_style: EditStyle | null
}

describe('what an edit starts from', () => {
  it.each(cases as Case[])('is changed as on the server: %#', (each) => {
    const { edit, style, carried: expected, carried_style: styled } = each
    expect(asksForLight({ ...edit, style })).toBe(each.asks)
    const { style: made, ...rest } = carried({ ...edit, style }, edit.raw ? undefined : 1)
    expect(rounded(rest)).toEqual(rounded(expected))
    expect(made ? rounded(tidyStyle(made)) : null).toEqual(styled && rounded(tidyStyle(styled)))
    if (made) expect(resultOf(made).temperature ?? 0).toBeCloseTo(rest.adjustments?.temperature ?? 0, 6)
  })

  it('stays when the edit starts from there already', () => {
    const edit = { raw: 1, adjustments: { temperature: 60 } }
    expect(carried(edit, 1)).toEqual(edit)
    expect(carried({ adjustments: { temperature: 60 } }, undefined).adjustments).toEqual({ temperature: 60 })
  })

  it('is the light for what newly asks for another one, if that is there', () => {
    for (const adjustments of [{}, { contrast: 20, exposure: 1 }]) {
      expect(baseAfter({ adjustments }, true)).toBe(1)
      expect(baseAfter({ adjustments }, false)).toBeUndefined()
    }
    for (const adjustments of [{ temperature: 5 }, { tint: -5 }, { exposure: -1 }]) {
      expect(baseAfter({ adjustments }, true), 'an edit from before stays with the picture').toBeUndefined()
      expect(baseAfter({ raw: 1, adjustments }, false), 'one from the light keeps it').toBe(1)
    }
  })

  it('is told only where it matters', () => {
    expect(settledBase({ raw: 1, adjustments: { contrast: 20 } }).raw).toBeUndefined()
    expect(settledBase({ raw: 1, adjustments: { tint: 20 } }).raw).toBe(1)
    // It takes back what the photo asks for, and so asks for it itself.
    expect(asksForLight({ masks: [{ adjustments: { temperature: 10 } }] })).toBe(true)
    expect(asksForLight({ masks: [{}, { adjustments: { contrast: 10 } }] })).toBe(false)
    expect([asks({ exposure: 1 }), asks({ exposure: -0.1 }), asks()]).toEqual([false, true, false])
  })

  it('lets the slider reach further on the light, and leads back', () => {
    for (let step = -100; step <= 100; step += 0.5) {
      expect(slider(1, acting(1, step))).toBeCloseTo(step, 9)
      expect(acting(undefined, step)).toBe(step)
      if (Math.abs(step) <= 25) expect(acting(1, step)).toBe(step)
    }
    expect([acting(1, 100), acting(1, -100)]).toEqual([180, -180])
  })

  it('leaves presets on the scale of a picture', () => {
    expect(asPreset(1, { contrast: 5, temperature: 60 }).temperature).toBeCloseTo(77.422, 3)
    expect(asPreset(1, { temperature: -95 })).toEqual({ temperature: -100 })
    expect(asPreset(undefined, { temperature: 60 })).toEqual({ temperature: 60 })
    expect(acting(1, laid(1, { temperature: 70 }).temperature)).toBeCloseTo(70, 9)
    expect(laid(undefined, { temperature: 70 })).toEqual({ temperature: 70 })
    expect(laid(1, { tint: 3 })).toEqual({ tint: 3 })
    expect(actingOn(1, { temperature: -100, tint: 3 })).toEqual({ temperature: -180, tint: 3 })
  })
})
