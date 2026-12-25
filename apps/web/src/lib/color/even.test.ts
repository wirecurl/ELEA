import { expect, it } from 'vitest'

import { apart, colorAt, lutOf, pictureOf } from '@/test/scene'

import { cases, scene } from '../../../../../crates/color/even-cases.json'
import { lightMap } from './even'
import { drawPicture } from './local'

it.each(cases)('draws $adjustments like the server', ({ adjustments, pixels }) => {
  const drawn = pictureOf(scene)
  drawPicture(lutOf(adjustments), drawn)
  for (const [place, expected] of pixels) {
    const color = colorAt(drawn, place)
    // The server rounds in another precision.
    expect(apart(color, expected), `${place.join()} is ${color.join()}`).toBeLessThanOrEqual(1)
  }
  expect(drawn.data[3]).toBe(255)
})

it('gives a copy in another size the light of the photo by its map', () => {
  const lut = lutOf({ evenLight: 100, exposure: 0.3 })
  const [large, small] = [pictureOf(scene, 2), pictureOf(scene)]
  const light = lightMap(large)
  drawPicture(lut, large, { light })
  drawPicture(lut, small, { light })
  for (const [[column, row]] of cases[0].pixels) {
    expect(apart(colorAt(small, [column, row]), colorAt(large, [2 * column, 2 * row]))).toBeLessThanOrEqual(2)
  }
})

it('draws pictures of any shape', () => {
  for (const [width, height] of [
    [1, 1],
    [1, 300],
    [700, 1],
  ]) {
    const data = Uint8ClampedArray.from({ length: 4 * width * height }, (_, index) => (index * 31) % 256)
    drawPicture(lutOf({ evenLight: 100 }), { data, width, height })
    expect(lightMap({ data, width, height }).cells.every(Number.isFinite)).toBe(true)
  }
})
