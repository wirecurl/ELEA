import { expect, it } from 'vitest'

import { areaOf, leftByBrightness, leftByTint, tintsIn } from './area'
import { brightnessMap } from './brightness'
import type { Pixels } from './grid'
import { rangeOf } from './pick'
import { tintMap } from './tint'

const [width, height] = [120, 80]
/** Red, dark red and blue beside each other. */
const COLOURS = [
  [200, 40, 40],
  [60, 8, 8],
  [60, 110, 230],
]
const photo: Pixels = {
  data: Uint8ClampedArray.from({ length: 4 * width * height }, (_, index) => {
    const column = Math.floor(index / 4) % width
    return COLOURS[Math.floor((3 * column) / width)][index % 4] ?? 255
  }),
  width,
  height,
}
const size = { width, height }
const whole = { left: 0, top: 0, ...size }
const everywhere = new Uint8Array(width * height).fill(200)
const red = rangeOf(photo.data.subarray(0, 4), 'srgb')
if ('unpicked' in red) throw new Error('red has a colour')
const byColour = leftByTint(red, tintsIn(tintMap(photo), photo))
const byBrightness = leftByBrightness({ low: 36, high: 100 }, brightnessMap(photo), photo)

/** How opaque an area is in the middle of each colour. */
const middles = ({ data }: ImageData) => [20, 60, 100].map((column) => data[4 * (40 * width + column) + 3])

it('shows a mask where its colour is, bright and dark', () => {
  expect(middles(areaOf(everywhere, size, whole, [byColour]))).toEqual([200, 200, 0])
})

it('shows what all the ranges of a mask leave', () => {
  expect(middles(areaOf(everywhere, size, whole))).toEqual([200, 200, 200])
  expect(middles(areaOf(everywhere, size, whole, [byBrightness]))).toEqual([200, 0, 200])
  expect(middles(areaOf(everywhere, size, whole, [byBrightness, byColour]))).toEqual([200, 0, 0])
})

it('shows in a part what is there in the whole', () => {
  const part = { left: 30, top: 10, width: 25, height: 5 }
  const { data } = areaOf(everywhere, size, whole, [byColour])
  const drawn = areaOf(everywhere, size, part, [byColour])
  for (let at = 0; at < part.width * part.height; at += 1) {
    const cell = (part.top + Math.floor(at / part.width)) * width + part.left + (at % part.width)
    expect(drawn.data[4 * at + 3]).toBe(data[4 * cell + 3])
  }
})
