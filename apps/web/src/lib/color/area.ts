import type { BrightnessRange } from '@/lib/api/schema.gen'

import { type BrightnessMap, leaves } from './brightness'
import { type Cells, lightAt, type Pixels } from './grid'

/** Where a mask with these cells is on a photo, as a picture that is opaque where all of it is. */
export function areaOf(cells: Uint8Array, { width, height }: Cells, narrowed?: Narrowed): ImageData {
  const area = new ImageData(width, height)
  for (let cell = 0; cell < cells.length; cell += 1) {
    if (cells[cell] === 0) continue
    area.data[4 * cell + 3] = cells[cell] * (narrowed ? leaves(narrowed.range, brightnessAt(narrowed, cell)) : 1)
  }
  return area
}

/** What a brightness range is judged by: a copy of the photo in the size of its map, which the coverage has, too. */
export interface Narrowed {
  range: BrightnessRange
  map: BrightnessMap
  picture: Pixels
}

const brightnessAt = ({ map, picture }: Narrowed, cell: number) =>
  map.cells[2 * cell] * Math.sqrt(lightAt(picture.data, 4 * cell)) + map.cells[2 * cell + 1]
