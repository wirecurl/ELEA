// @vitest-environment node
import { beforeAll, describe, expect, it } from 'vitest'

import type { Pixels } from '@/lib/color/grid'
import { apart, colorAt, pictureOf } from '@/test/scene'

import { cases, scene } from '../../../../../crates/detail/cases.json'
import { GRID, readFor } from './area'
// `mise run web:module` builds it.
import instantiate from './elea_web.wasm?init'
import { drawDetail } from './module'

/** A part of a picture as one of its own. */
function cut({ data, width }: Pixels, left: number, top: number, across: number, down: number): Pixels {
  const rows = Array.from({ length: down }, (_, row) => {
    const start = 4 * ((top + row) * width + left)
    return [...data.subarray(start, start + 4 * across)]
  })
  return { data: Uint8ClampedArray.from(rows.flat()), width: across, height: down }
}

describe('the module of crates/web', () => {
  let instance: WebAssembly.Instance
  beforeAll(async () => {
    instance = await instantiate()
  })

  it.each(cases)('draws as everywhere: $name', ({ scale, pixels, ...amounts }) => {
    const picture = pictureOf(scene)
    const drawn = { ...picture, data: drawDetail(instance, { ...amounts, scale, picture }) }
    expect(drawn.data).toHaveLength(picture.data.length)
    for (const [place, expected] of pixels) {
      const color = colorAt(drawn, place)
      expect(apart(color, expected), `${place.join()} is ${color.join()}`).toBeLessThanOrEqual(1)
    }
    expect(drawn.data[3]).toBe(255)
  })

  it('draws a part from what it is read with as it is in the whole', () => {
    const picture = pictureOf(scene, 4)
    const most = { sharpness: 100, radius: 3, protection: 0, noise: 100, colorNoise: 100, scale: 1 }
    const whole = { ...picture, data: drawDetail(instance, { ...most, picture }) }
    const part = { left: 6 * GRID + 5, top: 7 * GRID + 3, width: 90, height: 41 }
    const [left, across] = readFor(part.left, part.width, picture.width)
    const [top, down] = readFor(part.top, part.height, picture.height)
    expect(left).toBeGreaterThan(0)
    expect(top).toBeGreaterThan(0)
    expect(left + across).toBeLessThan(picture.width)
    expect(top + down).toBeLessThan(picture.height)
    const read = cut(picture, left, top, across, down)
    const drawn = { ...read, data: drawDetail(instance, { ...most, picture: read }) }
    const { width, height } = part
    expect(cut(drawn, part.left - left, part.top - top, width, height)).toEqual(
      cut(whole, part.left, part.top, width, height),
    )
  })

  it('refuses what is no picture, and goes on with the next', () => {
    const amounts = { sharpness: 50, radius: 1, protection: 30, noise: 0, colorNoise: 0, scale: 1 }
    const broken = { data: new Uint8ClampedArray(12), width: 2, height: 2 }
    expect(() => drawDetail(instance, { ...amounts, picture: broken })).toThrow()
    expect(() => drawDetail(instance, { ...amounts, picture: { ...broken, width: 0 } })).toThrow()
    expect(drawDetail(instance, { ...amounts, picture: { ...broken, width: 3 } })).toHaveLength(12)
  })
})
