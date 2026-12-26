import { describe, expect, it } from 'vitest'

import { apart, colorAt } from '@/test/scene'

import cases from '../../../../../crates/color/grain-cases.json'
import { drawGrain, grainOf } from './grain'

const plain = (width: number, height: number, color: readonly number[]) => ({
  data: Uint8ClampedArray.from({ length: 4 * width * height }, (_, index) => [...color, 90][index % 4]),
  width,
  height,
})

describe('grain', () => {
  it.each(cases)('is drawn like on the server with $grain', ({ grain, width, height, color, pixels }) => {
    const drawn = plain(width, height, color)
    drawGrain(drawn, grain, grainOf(grain, drawn))
    for (const [place, expected] of pixels) {
      const found = colorAt(drawn, place)
      expect(apart(found, expected), `${place.join()} is ${found.join()}`).toBeLessThanOrEqual(1)
    }
    expect(drawn.data[3]).toBe(90)
  })

  it('is the same at every amount, only stronger', () => {
    const [weak, strong] = [{ amount: 20 }, { amount: 40 }].map((grain) => {
      const drawn = plain(120, 90, [128, 128, 128])
      drawGrain(drawn, grain, grainOf({ amount: 100 }, drawn))
      return drawn.data
    })
    const off = weak.map((level, index) => Math.abs(2 * (level - 128) - (strong[index] - 128)))
    expect(Math.max(...off.filter((_, index) => index % 4 < 3))).toBeLessThanOrEqual(2)
  })

  it('is of the usual size unless it has another', () => {
    const usual = grainOf({ size: 25, roughness: 50 }, { width: 60, height: 40 })
    expect(grainOf({ size: undefined, roughness: undefined }, { width: 60, height: 40 })).toEqual(usual)
    expect(Math.max(...usual)).toBeGreaterThan(1)
  })

  it('fits pictures of any shape', () => {
    for (const [width, height] of [
      [1, 1],
      [1, 300],
      [2300, 3],
    ]) {
      expect(grainOf({ size: 0 }, { width, height }).every(Number.isFinite)).toBe(true)
    }
  })
})
