import { expect, test } from 'vitest'

import { lyingOf, UNEDITED, wayBackOf } from '@/lib/photo-edit'
import { affine, followedBy, pointOf } from '@/lib/projection'

import { warp } from './warp'

/** A picture whose pixels have the brightness that `at` says for their middle. */
function picture(width: number, height: number, at: (x: number, y: number) => number) {
  const made = new ImageData(width, height)
  for (let place = 0; place < width * height; place += 1) {
    const value = at((place % width) + 0.5, Math.floor(place / width) + 0.5)
    made.data.set([value, 255 - value, value / 2, 255], place * 4)
  }
  return made
}

const half = (source: ImageData) =>
  picture(source.width / 2, source.height / 2, (x, y) => {
    const [left, top] = [2 * x - 1, 2 * y - 1]
    const at = (column: number, row: number) => source.data[((top + row) * source.width + left + column) * 4]
    return (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4
  })

const SIZE = { width: 200, height: 120 }

test('every pixel shows what lies there in the photo', () => {
  const slope = (x: number, y: number) => 20 + x * 0.6 + y * 0.8
  const edit = { ...UNEDITED, mirrored: true, straighten: 5, perspective: { vertical: 60, horizontal: -25 } }
  const target = new ImageData(SIZE.width, SIZE.height)
  warp([picture(200, 120, slope)], wayBackOf(edit, SIZE), target)
  for (const [x, y] of [
    [60, 40],
    [140, 30],
    [100, 90],
  ]) {
    const spot = pointOf(wayBackOf(edit, SIZE), { x: x + 0.5, y: y + 0.5 })
    const [red, green, blue, alpha] = target.data.slice((y * 200 + x) * 4)
    const wanted = slope(spot.x, spot.y)
    expect(Math.abs(red - wanted)).toBeLessThan(1)
    expect(Math.abs(green - (255 - wanted))).toBeLessThan(1)
    expect(Math.abs(blue - wanted / 2)).toBeLessThan(1)
    expect(alpha).toBe(255)
  }
})

test('the outermost pixels go on beside the photo', () => {
  const target = new ImageData(4, 1)
  warp([picture(2, 1, (x) => (x < 1 ? 10 : 200))], affine(1, 0, 0, 1, -1, 0), target)
  expect([0, 4, 8, 12].map((place) => target.data[place])).toEqual([10, 10, 200, 200])
})

test('fine stripes run into one where the photo gets smaller instead of making new ones', () => {
  const stripes = picture(400, 240, (_, y) => (Math.floor(y) % 2 === 0 ? 0 : 255))
  const edit = { ...UNEDITED, perspective: { vertical: 100 } }
  const size = { width: 400, height: 240 }
  // A photo shown a third as large, whose lower part gets smaller still.
  const back = followedBy(affine(3, 0, 0, 3, 0, 0), wayBackOf(edit, size))
  const bottom = pointOf(lyingOf(edit, size), { x: 200, y: 240 }).y
  const target = new ImageData(133, Math.floor(bottom / 3))
  warp([stripes, half(stripes), half(half(stripes)), half(half(half(stripes)))], back, target)
  const column = Array.from({ length: target.height - 4 }, (_, row) => target.data[((row + 2) * 133 + 66) * 4])
  const lower = column.slice(column.length / 2)
  expect(Math.max(...lower) - Math.min(...lower)).toBeLessThan(30)
})
