import { describe, expect, it } from 'vitest'

import type { Adjustments } from '@/lib/api/schema.gen'

import cases from '../../../../../crates/color/cases.json'
import shown from '../../../../../crates/color/shown-cases.json'
import type { Cube } from './cube'
import { develop, type Develop } from './develop'
import { BUILT_IN_LOOKS } from './looks'
import { drawThrough, sample, shape } from './lut'
import { apply, clamp, decode, encode, P3_TO_SRGB, type Rgb, type Space } from './space'

/** What the server's parser makes of the `.cube` files among the cases. */
function cubeOf(text: string): Cube {
  const lines = text.trim().split('\n')
  const [, dimensions, size] = /LUT_([13])D_SIZE (\d+)/.exec(text) ?? []
  const high = /DOMAIN_MAX (.*)/.exec(text)?.[1].split(' ').map(Number) ?? [1, 1, 1]
  return {
    dimensions: dimensions === '1' ? 1 : 3,
    size: Number(size),
    low: [0, 0, 0],
    high: [high[0], high[1], high[2]],
    values: Float32Array.from(
      lines.filter((line) => /^[.\d]/.test(line)).flatMap((line) => line.split(' ').map(Number)),
    ),
  }
}

function developed(adjustments: Adjustments, space: Space = 'srgb', cube?: Cube): Develop {
  const result = develop(adjustments, space, cube)
  if (!result) throw new Error('the look is unknown')
  return result
}

const rgb = ([red, green, blue]: number[]): Rgb => [red, green, blue]

describe('the shared cases', () => {
  it.each(cases)('draws $name like the server in $space', ({ adjustments, space, cube, colors, shape: shapes }) => {
    const function_ = developed(
      adjustments as Adjustments,
      space === 'srgb' ? 'srgb' : 'display-p3',
      cube === undefined ? undefined : cubeOf(cube),
    )
    for (const [color, expected] of colors) {
      const actual = function_(rgb(color))
      for (const [index, channel] of actual.entries()) expect(channel).toBeCloseTo(expected[index], 6)
    }
    const lut = sample(function_, 2)
    for (const [channel, expected] of shapes) expect(shape(lut, channel)).toBeCloseTo(expected, 6)
  })

  it('has one for every look', () => {
    const drawn = new Set(cases.map(({ adjustments }) => (adjustments as Adjustments).look?.name))
    expect([...BUILT_IN_LOOKS.keys()].filter((name) => !drawn.has(name))).toEqual([])
  })
})

it.each(shown)('shows $displayP3 of Display P3 in sRGB like the server', ({ displayP3, srgb }) => {
  const [red, green, blue] = displayP3.map(decode)
  const light = apply(P3_TO_SRGB, [red, green, blue])
  for (const [index, channel] of light.entries()) expect(encode(clamp(channel))).toBeCloseTo(srgb[index], 6)
})

describe('drawing through a table', () => {
  it('comes within a step of 8 bits of the function', () => {
    const function_ = developed({ contrast: 30, temperature: 20, ranges: { blue: { luminance: -30 } } })
    const lut = sample(function_, 65)
    const colors = [0, 40, 128, 200, 255].flatMap((red) =>
      [0, 90, 255].flatMap((green) => [10, 128, 250].map((blue) => [red, green, blue])),
    )
    const pixels = Uint8ClampedArray.from(colors.flatMap((color) => [...color, 200]))
    drawThrough(lut, pixels)
    for (const [index, color] of colors.entries()) {
      const expected = function_(rgb(color.map((channel) => channel / 255)))
      for (const [channel, value] of expected.entries()) {
        expect(Math.abs(pixels[4 * index + channel] - 255 * value)).toBeLessThan(1.6)
      }
      expect(pixels[4 * index + 3]).toBe(200)
    }
  })

  it('leaves a picture as it is without settings', () => {
    const lut = sample(developed({}), 17)
    const before = Uint8ClampedArray.from({ length: 4096 }, (_, index) => (index * 37) % 256)
    const after = before.slice()
    drawThrough(lut, after)
    expect(after).toEqual(before)
  })
})

it('draws nothing with a look it does not know or whose table is missing', () => {
  expect(develop({ look: { name: 'later', strength: 50 } }, 'srgb')).toBeUndefined()
  expect(develop({ look: { name: 'clear', lut: '0'.repeat(64), strength: 50 } }, 'srgb')).toBeUndefined()
})
