import { describe, expect, it } from 'vitest'

import { apart, colorAt, lutOf, pictureOf } from '@/test/scene'

import { details, scene, vignettes } from '../../../../../crates/color/detail-cases.json'
import { detailMap } from './detail'
import { drawPicture, localOf, needsDetail, needsLight } from './local'
import { drawVignette, vignetteOver } from './vignette'

describe('texture, clarity and dehazing', () => {
  const photo = pictureOf(scene)
  const detail = detailMap(photo)

  it.each(details)('draw $adjustments like the server', ({ adjustments, pixels }) => {
    const drawn = { ...photo, data: photo.data.slice() }
    drawPicture(lutOf(adjustments), drawn, { detail })
    for (const [place, expected] of pixels) {
      const color = colorAt(drawn, place)
      expect(apart(color, expected), `${place.join()} is ${color.join()}`).toBeLessThanOrEqual(2)
    }
    expect(drawn.data[3]).toBe(255)
  })

  it('spare skin of every tone, in the shade as well', () => {
    const { width, cells } = detail.fine
    const skin = [
      [660, 510],
      [780, 470],
      [825, 540],
    ].map(([column, row]) => cells[2 * (row * width + column) + 1])
    expect(Math.min(...skin)).toBeGreaterThan(242)
    // The meadow.
    expect(cells[2 * (600 * width + 300) + 1]).toBeLessThan(13)
  })

  it('look the same in a smaller copy, by the map of the photo', () => {
    const lut = lutOf({ texture: 60, clarity: 60, dehaze: 40 })
    const [large, small] = [pictureOf(scene, 2), pictureOf(scene)]
    const map = detailMap(large)
    drawPicture(lut, large, { detail: map })
    drawPicture(lut, small, { detail: map })
    for (const [[column, row]] of details[0].pixels) {
      const inside = colorAt(large, [2 * column, 2 * row])
      expect(apart(colorAt(small, [column, row]), inside), `${column},${row}`).toBeLessThanOrEqual(6)
    }
  })

  it('can be drawn on pictures of any shape', () => {
    for (const [width, height] of [
      [1, 1],
      [1, 300],
      [700, 1],
      [2300, 3],
    ]) {
      const data = Uint8ClampedArray.from({ length: 4 * width * height }, (_, index) => (index * 31) % 256)
      const map = detailMap({ data, width, height })
      expect([...map.cells, ...map.air, map.lost].every(Number.isFinite)).toBe(true)
      drawPicture(lutOf({ texture: 100, clarity: 100, dehaze: 100, evenLight: 50 }), { data, width, height })
    }
  })

  it('ask only for what they need', () => {
    const needs = (settings: Parameters<typeof lutOf>[0]) =>
      [needsLight, needsDetail].map((is) => is(lutOf(settings, 2)))
    expect(needs({ exposure: 2, vignette: { amount: -20 } })).toEqual([false, false])
    expect(needs({ evenLight: 5 })).toEqual([true, false])
    expect(needs({ dehaze: -5 })).toEqual([false, true])
    expect(localOf({ exposure: 2, clarity: 0 })).toBeUndefined()
    expect(localOf({ exposure: 2, clarity: 50 })).toEqual({ even: 0, texture: 0, clarity: 0.5, dehaze: 0, exposure: 2 })
  })
})

describe('a vignette', () => {
  const plain = ({ width, height, color }: (typeof vignettes)[number]) => ({
    data: Uint8ClampedArray.from({ length: 4 * width * height }, (_, index) => [...color, 90][index % 4]),
    width,
    height,
  })

  it.each(vignettes)('is drawn like on the server with $vignette', (example) => {
    const drawn = plain(example)
    drawVignette(drawn, example.vignette)
    for (const [place, expected] of example.pixels) {
      expect(apart(colorAt(drawn, place), expected), place.join()).toBeLessThanOrEqual(1)
    }
    expect(drawn.data[3]).toBe(90)
  })

  it.each(vignettes)('is the same as a layer with $vignette', (example) => {
    const { vignette, width, height } = example
    const drawn = plain(example)
    const { data } = vignetteOver(vignette, width, height)
    for (let index = 0; index < data.length; index += 4) {
      const part = data[index + 3] / 255
      for (let channel = index; channel < index + 3; channel += 1) {
        drawn.data[channel] = drawn.data[channel] * (1 - part) + data[channel] * part
      }
    }
    for (const [place, expected] of example.pixels) {
      expect(apart(colorAt(drawn, place), expected), place.join()).toBeLessThanOrEqual(1)
    }
  })
})
