import type { Adjustments, Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { activeMasks, withMask } from '@/lib/masks'

import { cellsOfMask, coverageOf, coverageSize } from './coverage'
import type { Cube } from './cube'
import { develop } from './develop'
import type { Cells } from './grid'
import { amountsOf, localOf } from './local'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE, type MaskLayer, sample, SMALL_LUT_SIZE, type Table } from './lut'
import type { Space } from './space'

/** What of an edit is light and colour. */
export type Colours = Pick<PhotoEdit, 'adjustments' | 'masks'>

/** How finely the tables of masks are made beside one of the photo: more coarsely, as there may be eight of them. */
const maskSize = (size: number) => (size === LUT_SIZE ? FAST_LUT_SIZE : SMALL_LUT_SIZE)

/** Keeps what was made or used in the last round, by what it was made of. */
function keeper<T>() {
  let before = new Map<string, T>()
  let now = new Map<string, T>()
  return {
    next: () => {
      before = now
      now = new Map()
    },
    of: (source: unknown, make: () => T): T => {
      const key = JSON.stringify(source)
      const found = now.get(key) ?? before.get(key) ?? make()
      now.set(key, found)
      return found
    },
  }
}

/**
 * Makes the tables of light and colour, and keeps those it made last: a slider or a handle that moves leaves most of
 * them as they are. They are for a photo in `photo` pixels, whose numbers are of `space`. `imported` is the table of its
 * look when that is an imported one; what is made is `undefined` when the look is unknown or its table missing.
 */
export function tableMaker() {
  const tables = keeper<Table | undefined>()
  const places = keeper<Uint8Array>()
  return (
    { adjustments = {}, masks }: Colours,
    size: number,
    photo: Cells,
    space: Space,
    imported?: Cube,
  ): Lut | undefined => {
    tables.next()
    places.next()
    const tableOf = (settings: Adjustments, steps: number) =>
      // A vignette and grain come later.
      tables.of([{ ...settings, vignette: undefined, grain: undefined }, steps, space, imported !== undefined], () => {
        const pixel = develop(settings, space, imported)
        return pixel && sample(pixel, steps)
      })
    const cellsFor = ({ gradient, circle, strokes, inverted, parts }: Mask) => {
      const place = { gradient, circle, strokes, inverted, parts }
      return places.of([place, photo], () => cellsOfMask(place, photo))
    }

    const table = tableOf(adjustments, size)
    const active = activeMasks(masks)
    if (!table || active.length === 0) return table && { ...table, local: localOf(adjustments) }
    const local = amountsOf(adjustments)
    const layers = active.flatMap((mask): MaskLayer[] => {
      const together = withMask(adjustments, mask)
      const { texture, clarity, dehaze, exposure } = amountsOf(together)
      const own = tableOf(together, maskSize(size))
      const more = {
        texture: texture - local.texture,
        clarity: clarity - local.clarity,
        dehaze: dehaze - local.dehaze,
        exposure: exposure - local.exposure,
      }
      return own ? [{ table: own, exposure, more, range: mask.brightness, color: mask.color }] : []
    })
    return { ...table, local, masks: { layers, coverage: coverageOf(active.map(cellsFor), coverageSize(photo)) } }
  }
}
