import type { BrightnessRange } from '@/lib/api/schema.gen'
import type { Rect } from '@/lib/photo-edit'

import { type BrightnessMap, leaves } from './brightness'
import { type Cells, lightOf, type Pixels } from './grid'

/** Where a mask with these cells is on `part` of a photo, as a picture that is opaque where all of it is. */
export function areaOf(cells: Uint8Array, { width }: Cells, part: Rect, narrowed?: Narrowed): ImageData {
  const area = new ImageData(part.width, part.height)
  const left = narrowed && leftOf(narrowed)
  for (let at = 0; at < part.width * part.height; at += 1) {
    const cell = (part.top + Math.floor(at / part.width)) * width + part.left + (at % part.width)
    if (cells[cell] === 0) continue
    area.data[4 * at + 3] = cells[cell] * (left?.(cell) ?? 1)
  }
  return area
}

/** What a brightness range is judged by: a copy of the photo in the size of its map, which the coverage has, too. */
export interface Narrowed {
  range: BrightnessRange
  map: BrightnessMap
  picture: Pixels
}

/** Tells how much the range leaves of a cell. */
function leftOf({ range, map: { cells }, picture }: Narrowed): (cell: number) => number {
  const lightAt = lightOf(picture)
  return (cell) => leaves(range, cells[2 * cell] * Math.sqrt(lightAt(4 * cell)) + cells[2 * cell + 1])
}
