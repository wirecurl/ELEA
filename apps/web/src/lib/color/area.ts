import type { BrightnessRange, Mask } from '@/lib/api/schema.gen'

import { type BrightnessMap, leaves } from './brightness'
import { cellsOfMask, coverageSize } from './coverage'
import { type Cells, lightAt, type Pixels } from './grid'

/** Where a mask is on a photo in `photo` pixels, as a picture that is opaque where all of it is. */
export function areaOf(mask: Mask, photo: Cells, narrowed?: Narrowed): ImageData {
  const { width, height } = coverageSize(photo)
  const area = new ImageData(width, height)
  const cells = cellsOfMask(mask, photo)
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
