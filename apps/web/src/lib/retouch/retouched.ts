import type { RedEye, RetouchSpot } from '@/lib/api/schema.gen'
import { drawnIn, sizeOf, type Source } from '@/lib/color/painter'
import { alike, spaceOf } from '@/lib/color/source-space'
import type { Space } from '@/lib/color/space'
import type { Rect, Size } from '@/lib/photo-edit'
import type { SensorLight } from '@/lib/relight/light'

import { areaOf, NO_EYES } from './eyes'
import { requestChanges, requestDarkened, requestSpots } from './requests'
import { NO_SPOTS, sameSpots } from './spots'

/** The colours of a file that a canvas can hold. */
export const COLOURS: CanvasRenderingContext2DSettings = { colorSpace: 'display-p3' }
/** The numbers of a picture without a profile, which only this space leaves as they are. */
const CODES: CanvasRenderingContext2DSettings = { colorSpace: 'srgb' }

/** So many pictures of a photo are kept, for going back and forth between its edits. */
const KEPT = 4

/** A part of a photo of `size` pixels as its file has it. */
export interface Ground {
  size: Size
  within: Rect
  /** The space the server has the numbers of the photo in, which count for how red an eye is. */
  space: Space
  /** Of the canvases it is drawn into. */
  settings: CanvasRenderingContext2DSettings
  picture: HTMLCanvasElement
  /** Gives what lies beyond that part. */
  readBeyond: (area: Rect) => ImageData
}

/** What an edit does to a photo before all else: first come its spots, then its red eyes. */
export interface Retouch {
  retouch?: readonly RetouchSpot[]
  eyes?: readonly RedEye[]
}

/** A part of a photo with spots. */
interface Healed {
  spots: readonly RetouchSpot[]
  healed: HTMLCanvasElement
}

/** The same retouched, its eyes included. */
export interface Drawn extends Healed {
  picture: HTMLCanvasElement
}

function contextOf(canvas: HTMLCanvasElement, settings: CanvasRenderingContext2DSettings): CanvasRenderingContext2D {
  const context = canvas.getContext('2d', settings)
  if (!context) throw new Error('no canvas for the spots')
  return context
}

/** What two areas share; none that has no pixels. */
function shared(one: Rect, other: Rect): Rect[] {
  const [left, top] = [Math.max(one.left, other.left), Math.max(one.top, other.top)]
  const width = Math.min(one.left + one.width, other.left + other.width) - left
  const height = Math.min(one.top + one.height, other.top + other.height) - top
  return width > 0 && height > 0 ? [{ left, top, width, height }] : []
}

/** Draws a part of a photo with its spots and eyes, going on from what was drawn of it `last`. */
export async function drawRetouch(
  ground: Ground,
  { retouch: spots = NO_SPOTS, eyes = NO_EYES }: Retouch,
  last?: Healed,
): Promise<Drawn> {
  const before = last ?? { spots: NO_SPOTS, healed: ground.picture }
  const healed = sameSpots(before.spots, spots) ? before.healed : await drawSpots(ground, spots, last)
  return { spots, healed, picture: await drawEyes(ground, healed, eyes) }
}

/** Of what `last` has with other spots, only what differs is drawn. */
async function drawSpots(
  { size, within, settings, picture: bare, readBeyond }: Ground,
  spots: readonly RetouchSpot[],
  last: Healed | undefined,
): Promise<HTMLCanvasElement> {
  const from = contextOf(bare, settings)
  let colorSpace: PredefinedColorSpace = 'srgb'
  const read = (area: Rect) => {
    const [x, y] = [area.left - within.left, area.top - within.top]
    const isWithin = x >= 0 && y >= 0 && x + area.width <= within.width && y + area.height <= within.height
    const pixels = isWithin ? from.getImageData(x, y, area.width, area.height) : readBeyond(area)
    // Not every browser has a canvas of the colours that were asked for.
    colorSpace = pixels.colorSpace
    return { area, data: new Uint8ClampedArray(pixels.data) }
  }
  const areas = last
    ? (await requestChanges(size, last.spots, spots)).flatMap((area) => shared(area, within))
    : [within]
  const parts = await Promise.all(areas.map((area) => requestSpots({ spots, size, within: area }, read)))
  const picture = drawnIn(last?.healed ?? bare, within, settings)
  const context = contextOf(picture, settings)
  if (last) {
    for (const { left, top, width, height } of areas) {
      const [x, y] = [left - within.left, top - within.top]
      context.drawImage(bare, x, y, width, height, x, y, width, height)
    }
  }
  for (const { area, data } of parts.flat()) {
    const pixels = new ImageData(data, area.width, area.height, { colorSpace })
    context.putImageData(pixels, area.left - within.left, area.top - within.top)
  }
  return picture
}

async function drawEyes(
  { size, within, space: colorSpace, settings }: Ground,
  healed: HTMLCanvasElement,
  eyes: readonly RedEye[],
): Promise<HTMLCanvasElement> {
  const areas = eyes.flatMap((eye) => shared(areaOf(eye, size), within))
  if (areas.length === 0) return healed
  const from = contextOf(healed, settings)
  const parts = areas.map((area) => {
    const [x, y] = [area.left - within.left, area.top - within.top]
    const { data } = from.getImageData(x, y, area.width, area.height, { colorSpace })
    return { area, data: new Uint8ClampedArray(data) }
  })
  // Each part gets all of the eyes, so it does not matter that some may overlap.
  const drawn = await requestDarkened(eyes, size, parts)
  const picture = drawnIn(healed, within, settings)
  const context = contextOf(picture, settings)
  for (const { area, data } of drawn) {
    const pixels = new ImageData(data, area.width, area.height, { colorSpace })
    context.putImageData(pixels, area.left - within.left, area.top - within.top)
  }
  return picture
}

interface Known {
  ground: Ground
  /** The last one first. */
  drawn: readonly { retouch: string; result: Promise<Drawn> }[]
  /** What another picture can go on from. */
  last?: Drawn
}
const known = new WeakMap<Source, Known>()
/** The spots of pictures that have any. */
const spotted = new WeakMap<Source, readonly RetouchSpot[]>()

function groundOf(source: Source, settings: CanvasRenderingContext2DSettings): Ground {
  const size = sizeOf(source)
  const readBeyond = () => {
    throw new Error('there is nothing beyond the photo')
  }
  const picture = drawnIn(source, size, settings)
  return { size, within: { left: 0, top: 0, ...size }, space: spaceOf(source), settings, picture, readBeyond }
}

/** The photo in a picture with its spots and eyes, if there are any. */
export async function withRetouch<S extends Source>(source: S, { retouch = NO_SPOTS, eyes = NO_EYES }: Retouch) {
  if (retouch.length === 0 && eyes.length === 0) return source
  const { picture } = await retouched(source, { retouch, eyes }, COLOURS)
  spotted.set(picture, retouch)
  return alike(picture, source)
}

/** Tells that a picture has the spots of the one it was made of. */
export function spottedAs<S extends Source>(made: S, source: Source): S {
  const spots = spotted.get(source)
  if (spots) spotted.set(made, spots)
  return made
}

/**
 * The light behind a photo with the spots that this picture of it has, or what they cover would come back with it. Red
 * eyes leave it as it is. `undefined` when it cannot be drawn: an edit is only nearly right without it, but whole.
 */
export const lightUnder = (photo: Source, light: SensorLight): Promise<SensorLight | undefined> =>
  healedLight(light, spotted.get(photo) ?? NO_SPOTS)

/** As {@link lightUnder}, for a picture that is to get these spots. */
export async function healedLight(
  light: SensorLight,
  retouch: readonly RetouchSpot[],
): Promise<SensorLight | undefined> {
  if (retouch.length === 0) return light
  try {
    return { ...light, picture: (await retouched(light.picture, { retouch }, CODES)).healed }
  } catch {
    return undefined
  }
}

const keyOf = ({ retouch, eyes }: Retouch) => JSON.stringify([retouch, eyes])

function retouched(source: Source, retouch: Retouch, settings: CanvasRenderingContext2DSettings): Promise<Drawn> {
  const wanted = keyOf(retouch)
  const held = known.get(source) ?? { ground: groundOf(source, settings), drawn: [] }
  known.set(source, held)
  const there = held.drawn.find((each) => each.retouch === wanted)
  const entry = there ?? { retouch: wanted, result: draw(held, retouch) }
  held.drawn = [entry, ...held.drawn.filter((each) => each !== entry)].slice(0, KEPT)
  return entry.result
}

async function draw(held: Known, retouch: Retouch): Promise<Drawn> {
  try {
    const drawn = await drawRetouch(held.ground, retouch, held.last)
    held.last = drawn
    return drawn
  } catch (error) {
    // What failed is tried again.
    const wanted = keyOf(retouch)
    held.drawn = held.drawn.filter((each) => each.retouch !== wanted)
    throw error
  }
}
