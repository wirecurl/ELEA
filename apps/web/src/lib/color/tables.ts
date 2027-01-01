import type { Adjustments, Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { actingOn, asks } from '@/lib/base'
import { activeMasks, withMask } from '@/lib/masks'

import { cellsOfMask, coverageOf, coverageSize, subjectOf } from './coverage'
import type { Cube } from './cube'
import { develop } from './develop'
import type { Cells } from './grid'
import { amountsOf, localOf } from './local'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE, type MaskLayer, sample, SMALL_LUT_SIZE, type Table } from './lut'
import type { Space } from './space'

/** What of an edit is light and colour. */
export type Colours = Pick<PhotoEdit, 'adjustments' | 'masks' | 'raw'>

/** Knows the light of the sensor behind a photo. */
export interface Relighter {
  /** What tells its photo from others. */
  rendering: object
  /** What settings that ask for other light change about it. */
  table: (settings: Adjustments, size: number) => Table
}

/** Settings without what a {@link Relighter} does. Brighter light has nothing to show that the picture has not. */
const besideLight = (settings: Adjustments): Adjustments => ({
  ...settings,
  exposure: Math.max(settings.exposure ?? 0, 0),
  temperature: undefined,
  tint: undefined,
})

/** How finely the tables of masks are made beside one of the photo: more coarsely, as there may be eight of them. */
const maskSize = (size: number) => (size === LUT_SIZE ? FAST_LUT_SIZE : SMALL_LUT_SIZE)

/**
 * The least samples along each side of a table of other light, which follows its bends close to white. With half as many,
 * grey walls turn red in a warmer light.
 */
const LEAST_RELIGHT_SIZE = FAST_LUT_SIZE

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
 * look when that is an imported one; what is made is `undefined` when the look is unknown or its table missing. An edit
 * that starts from the light needs `relighter`. Without it, it is drawn as near to that as the picture allows.
 */
export function tableMaker() {
  const tables = keeper<Table | undefined>()
  const places = keeper<Uint8Array>()
  const relights = keeper<Table>()
  return (
    { adjustments = {}, masks, raw }: Colours,
    size: number,
    photo: Cells,
    space: Space,
    imported?: Cube,
    relighter?: Relighter,
  ): Lut | undefined => {
    tables.next()
    places.next()
    relights.next()
    const isLit = Boolean(raw) && relighter !== undefined
    const tableOf = (given: Adjustments, steps: number) => {
      const settings = isLit ? besideLight(given) : actingOn(raw, given)
      // A vignette and grain come later.
      return tables.of(
        [{ ...settings, vignette: undefined, grain: undefined }, steps, space, imported !== undefined],
        () => {
          const pixel = develop(settings, space, imported)
          return pixel && sample(pixel, steps)
        },
      )
    }
    const relightOf = (settings: Adjustments, given: number) => {
      if (!isLit || !relighter || !asks(settings)) return undefined
      const steps = Math.max(given, LEAST_RELIGHT_SIZE)
      const { temperature, tint, exposure = 0 } = settings
      const light = { temperature, tint, exposure: Math.min(exposure, 0) }
      return relights.of([light, steps, space, relighter.rendering], () => relighter.table(light, steps))
    }
    const cellsFor = ({ gradient, circle, subject, strokes, inverted, parts }: Mask, ofSubject: boolean) => {
      const place = { gradient, circle, subject, strokes, inverted, parts }
      const isWhole = ofSubject && subjectOf(place) !== undefined
      return places.of([place, isWhole, photo], () => cellsOfMask(place, photo, isWhole))
    }

    const table = tableOf(adjustments, size)
    const active = activeMasks(masks)
    const relight = relightOf(adjustments, size)
    if (!table || active.length === 0) {
      return table && { ...table, local: relight ? amountsOf(adjustments) : localOf(adjustments), relight }
    }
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
      if (!own) return []
      const table = {
        table: own,
        relight: relightOf(together, maskSize(size)),
        exposure: isLit ? Math.max(exposure, 0) : exposure,
      }
      return [{ ...table, more, range: mask.brightness, color: mask.color, subject: subjectOf(mask) }]
    })
    const isOfSubject = active.some((mask) => subjectOf(mask) !== undefined)
    const cells = (ofSubject: boolean) => active.map((mask) => cellsFor(mask, ofSubject))
    const coverage = coverageOf(cells(false), coverageSize(photo), isOfSubject ? cells(true) : undefined)
    return { ...table, local, relight, masks: { layers, coverage } }
  }
}
