import { expect, it } from 'vitest'

import type { Adjustments } from '@/lib/api/schema.gen'

import { cases, scene } from '../../../../../crates/color/even-cases.json'
import { develop } from './develop'
import { drawPicture, evenOf, lightMap } from './even'
import { type Lut, sample } from './lut'

function lutOf(adjustments: Adjustments): Lut {
  const pixel = develop(adjustments)
  if (!pixel) throw new Error('there is no look')
  return { ...sample(pixel, 65), even: evenOf(adjustments) }
}

/** The scene of the shared cases, each of its pixels `scale` times across and down. */
function picture(scale = 1) {
  const [width, height] = [scene.width * scale, scene.height * scale]
  const data = new Uint8ClampedArray(4 * width * height).fill(255)
  for (let index = 0; index < width * height; index += 1) {
    const [column, row] = [Math.floor((index % width) / scale), Math.floor(index / width / scale)]
    const area = scene.areas.findLast(
      ({ left, top, width: across, height: down }) =>
        column >= left && column < left + across && row >= top && row < top + down,
    )
    const field = Math.floor(column / scene.field) + Math.floor(row / scene.field)
    if (area) data.set(area.colors[field % 2], 4 * index)
  }
  return { data, width, height }
}

type Picture = ReturnType<typeof picture>

const at = ({ data, width }: Picture, [column, row]: number[]) => {
  const start = 4 * (row * width + column)
  return [...data.slice(start, start + 3)]
}

/** The largest difference between two colours, 0 to 255. */
const apart = (a: number[], b: number[]) => Math.max(...a.map((channel, index) => Math.abs(channel - b[index])))

it.each(cases)('draws $adjustments like the server', ({ adjustments, pixels }) => {
  const drawn = picture()
  drawPicture(lutOf(adjustments), drawn)
  for (const [place, expected] of pixels) {
    // The server rounds in another precision.
    expect(apart(at(drawn, place), expected), `${place.join()} is ${at(drawn, place).join()}`).toBeLessThanOrEqual(1)
  }
  expect(drawn.data[3]).toBe(255)
})

it('gives a copy in another size the light of the photo by its map', () => {
  const lut = lutOf({ evenLight: 100, exposure: 0.3 })
  const [large, small] = [picture(2), picture()]
  const map = lightMap(large)
  drawPicture(lut, large, map)
  drawPicture(lut, small, map)
  for (const [[column, row]] of cases[0].pixels) {
    const place = [column, row]
    expect(apart(at(small, place), at(large, [2 * column, 2 * row]))).toBeLessThanOrEqual(2)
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

it('has nothing to do without its slider', () => {
  expect(evenOf({ exposure: 2 })).toBeUndefined()
  expect(evenOf({ evenLight: 0 })).toBeUndefined()
  expect(evenOf({ evenLight: 50 })).toEqual({ amount: 0.5, exposure: 0 })
})
