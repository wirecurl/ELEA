import type { BrightnessRange, TintRange } from '@/lib/api/schema.gen'
import type { Rect } from '@/lib/photo-edit'

import { type BrightnessMap, leaves } from './brightness'
import { type Cells, LEVELS, lightOf, type Pixels, wholeOf } from './grid'
import { reader } from './local'
import { leavesTint, rowsOf, TINT_CHANNELS, type TintMap } from './tint'

/** Tells how much a range leaves of a cell. */
export type Left = (cell: number) => number

/** Where a mask with these cells is on `part` of a photo, as a picture that is opaque where all of it is. */
export function areaOf(cells: Uint8Array, { width }: Cells, part: Rect, ranges: readonly Left[] = []): ImageData {
  const area = new ImageData(part.width, part.height)
  for (let at = 0; at < part.width * part.height; at += 1) {
    const cell = (part.top + Math.floor(at / part.width)) * width + part.left + (at % part.width)
    if (cells[cell] === 0) continue
    area.data[4 * at + 3] = ranges.reduce((left, leftOf) => left * leftOf(cell), cells[cell])
  }
  return area
}

/** `picture` is a copy of the photo in the size of the map, which the coverage has, too. */
export function leftByBrightness(range: BrightnessRange, { cells }: BrightnessMap, picture: Pixels): Left {
  const lightAt = lightOf(picture)
  return (cell) => leaves(range, cells[2 * cell] * Math.sqrt(lightAt(4 * cell)) + cells[2 * cell + 1])
}

/** How red and how yellow each cell of `picture` is, a copy of the photo in the size of the coverage. */
export function tintsIn(map: TintMap, picture: Pixels): Float32Array {
  const { data, width, height } = picture
  const tints = new Float32Array(2 * width * height)
  const place = reader(map.cells, map, TINT_CHANNELS, { width, height, whole: wholeOf(picture) })
  for (let cell = 0; cell < width * height; cell += 1) {
    if (cell % width === 0) place.row(cell / width)
    place.column(cell % width)
    const r = Math.sqrt(LEVELS[data[4 * cell]])
    const g = Math.sqrt(LEVELS[data[4 * cell + 1]])
    const b = Math.sqrt(LEVELS[data[4 * cell + 2]])
    tints[2 * cell] = place.at(0) * r + place.at(1) * g + place.at(2) * b + place.at(3)
    tints[2 * cell + 1] = place.at(4) * r + place.at(5) * g + place.at(6) * b + place.at(7)
  }
  return tints
}

export function leftByTint(range: TintRange, tints: Float32Array): Left {
  const rows = rowsOf(range)
  return (cell) => leavesTint(rows, range.inverted ?? false, tints[2 * cell], tints[2 * cell + 1])
}
