import { expect, it } from 'vitest'

import type { Adjustments } from '@/lib/api/schema.gen'

import cases from '../../../../../crates/color/pick-cases.json'

import { RANGES } from './color'
import { aimOf, patchAround, rangeOf, whiteOf } from './pick'
import { swatchOf } from './tint'

const patchOf = (pixels: number[][]) =>
  new Uint8ClampedArray(
    pixels.flatMap(([red, green, blue, count]) => Array.from({ length: count }, () => [red, green, blue, 255]).flat()),
  )
const spaceOf = (name: string) => (name === 'srgb' ? 'srgb' : 'display-p3')

it.each(cases.patches)('takes what is around $place of $size', ({ size: [width, height], place, patch }) => {
  const found = patchAround(place, { width, height })
  expect(found ? [found.left, found.top, found.width, found.height] : null).toEqual(patch)
})

it.each(cases.whites)('finds the same white as the crate: $name in $space', ({ space, pixels, white }) => {
  const found = whiteOf(patchOf(pixels), spaceOf(space))
  if (typeof white === 'string') expect(found).toEqual({ unpicked: white })
  else expect(found).toEqual({ temperature: white.found[0], tint: white.found[1] })
})

it.each(cases.aims)('aims at the same ranges as the crate: $name in $space', ({ space, pixels, adjustments, aim }) => {
  const settings: Adjustments = adjustments
  const found = aimOf(patchOf(pixels), spaceOf(space), settings)
  const [range, beside] = aim ?? []
  expect(found?.range).toBe(typeof range === 'number' ? RANGES[range] : undefined)
  if (!Array.isArray(beside)) return expect(found?.beside).toBeUndefined()
  expect(found?.beside?.range).toBe(RANGES[beside[0]])
  expect(found?.beside?.share).toBeCloseTo(beside[1], 9)
})

it.each(cases.ranges)('finds the same colour as the crate: $name in $space', ({ space, pixels, range }) => {
  const found = rangeOf(patchOf(pixels), spaceOf(space))
  expect(found).toEqual(typeof range === 'string' ? { unpicked: range } : range.range)
})

it.each(cases.swatches)('shows the colour %j as %j', ([red, yellow], shown) => {
  expect(swatchOf({ red, yellow })).toEqual(shown)
})
