import type { BrightnessRange } from '@/lib/api/schema.gen'

import { blurred, type Cells, cellsOf, guided, lightOf, means, type Pixels, smooth, type Values } from './grid'

/*
 * How bright a photo is around each place, for the brightness ranges of masks. Why and how is told in the crate
 * `elea-color` (`brightness.rs`), which this follows and whose `mask-cases.json` it is tested against.
 */

/** The longer side of the map, which that of a coverage has, too. */
export const MASK_SIDE = 1024
const AROUND = 256
const EDGES = 120
const DETAIL = 0.012
/** Over how much a range fades beyond its ends. */
export const RANGE_FADE = 0.2

export interface BrightnessMap extends Cells {
  /** Two numbers a cell: the brightness is the root of the light of the pixel times the first plus the second. */
  cells: Values
}

export function brightnessMap(picture: Pixels): BrightnessMap {
  const { width, height } = cellsOf(picture, MASK_SIDE)
  const long = Math.max(width, height)
  const lightAt = lightOf(picture)
  const roots = means(picture, { width, height }, 1, (pixel) => lightAt(4 * pixel)).map(Math.sqrt)
  const radius = Math.max(Math.floor(long / AROUND), 1)
  const brightest = blurred(spread(roots, width, radius), width, radius)
  const { slopes, offsets } = guided(roots, brightest, width, Math.max(Math.floor(long / EDGES), 1), DETAIL)
  const cells = new Float32Array(2 * roots.length)
  for (let cell = 0; cell < slopes.length; cell += 1) {
    cells[2 * cell] = slopes[cell]
    cells[2 * cell + 1] = offsets[cell]
  }
  return { width, height, cells }
}

/** The largest value of the square around each. */
function spread(values: Values, width: number, radius: number): Values {
  const height = values.length / width
  const across = values.slice()
  for (let index = 0; index < values.length; index += 1) {
    const column = index % width
    const end = index + Math.min(radius, width - 1 - column)
    for (let at = index - Math.min(radius, column); at <= end; at += 1) {
      if (values[at] > across[index]) across[index] = values[at]
    }
  }
  const result = across.slice()
  for (let index = 0; index < values.length; index += 1) {
    const row = Math.floor(index / width)
    const end = index + width * Math.min(radius, height - 1 - row)
    for (let at = index - width * Math.min(radius, row); at <= end; at += width) {
      if (across[at] > result[index]) result[index] = across[at]
    }
  }
  return result
}

/** How much a range leaves of a mask where the photo is this bright, 0 to 1. */
export function leaves({ low, high, inverted }: BrightnessRange, brightness: number): number {
  const at = Math.min(Math.max(brightness, 0), 1)
  const left = smooth(1 + (at - low / 100) / RANGE_FADE) * (1 - smooth((at - high / 100) / RANGE_FADE))
  return inverted ? 1 - left : left
}
