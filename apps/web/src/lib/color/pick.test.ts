import { expect, it } from 'vitest'

import cases from '../../../../../crates/color/pick-cases.json'

import { patchAround, whiteOf } from './pick'

it.each(cases.patches)('takes what is around $place of $size', ({ size: [width, height], place, patch }) => {
  const found = patchAround(place, { width, height })
  expect(found ? [found.left, found.top, found.width, found.height] : null).toEqual(patch)
})

it.each(cases.whites)('finds the same white as the crate: $name in $space', ({ space, pixels, white }) => {
  const patch = new Uint8ClampedArray(
    pixels.flatMap(([red, green, blue, count]) => Array.from({ length: count }, () => [red, green, blue, 255]).flat()),
  )
  const found = whiteOf(patch, space === 'srgb' ? 'srgb' : 'display-p3')
  if (typeof white === 'string') expect(found).toEqual({ unpicked: white })
  else expect(found).toEqual({ temperature: white.found[0], tint: white.found[1] })
})
