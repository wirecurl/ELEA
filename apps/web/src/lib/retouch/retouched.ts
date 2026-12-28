import type { RetouchSpot } from '@/lib/api/schema.gen'
import { drawnIn, sizeOf, type Source } from '@/lib/color/painter'
import { alike } from '@/lib/color/source-space'
import type { Rect, Size } from '@/lib/photo-edit'

import { requestChanges, requestSpots } from './requests'
import { NO_SPOTS } from './spots'

/** The colours of a file that a canvas can hold. */
export const COLOURS: CanvasRenderingContext2DSettings = { colorSpace: 'display-p3' }

/** So many pictures of a photo are kept, for going back and forth between its edits. */
const KEPT = 4

/** A part of a photo of `size` pixels as its file has it. */
export interface Ground {
  size: Size
  within: Rect
  picture: HTMLCanvasElement
  /** Gives what lies beyond that part. */
  readBeyond: (area: Rect) => ImageData
}

/** The same part with spots. */
export interface Drawn {
  spots: readonly RetouchSpot[]
  picture: HTMLCanvasElement
}

function contextOf(canvas: HTMLCanvasElement): CanvasRenderingContext2D {
  const context = canvas.getContext('2d', COLOURS)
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

/** Draws a part of a photo with its spots. Of what `last` has with others, only what differs is drawn. */
export async function drawSpots(
  { size, within, picture: bare, readBeyond }: Ground,
  spots: readonly RetouchSpot[],
  last?: Drawn,
): Promise<HTMLCanvasElement> {
  const from = contextOf(bare)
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
  const picture = drawnIn(last?.picture ?? bare, within, COLOURS)
  const context = contextOf(picture)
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

interface Known {
  ground: Ground
  /** The last one first. */
  drawn: readonly { spots: string; result: Promise<Drawn> }[]
  /** What another picture can go on from. */
  last?: Drawn
}
const known = new WeakMap<Source, Known>()

function groundOf(source: Source): Ground {
  const size = sizeOf(source)
  const readBeyond = () => {
    throw new Error('there is nothing beyond the photo')
  }
  return { size, within: { left: 0, top: 0, ...size }, picture: drawnIn(source, size, COLOURS), readBeyond }
}

/** The photo in a picture with its spots, if there are any. */
export const withSpots = async <S extends Source>(source: S, spots: readonly RetouchSpot[] = NO_SPOTS) =>
  spots.length > 0 ? alike((await retouched(source, spots)).picture, source) : source

function retouched(source: Source, spots: readonly RetouchSpot[]): Promise<Drawn> {
  const wanted = JSON.stringify(spots)
  const held = known.get(source) ?? { ground: groundOf(source), drawn: [] }
  known.set(source, held)
  const there = held.drawn.find((each) => each.spots === wanted)
  const entry = there ?? { spots: wanted, result: draw(held, spots) }
  held.drawn = [entry, ...held.drawn.filter((each) => each !== entry)].slice(0, KEPT)
  return entry.result
}

async function draw(held: Known, spots: readonly RetouchSpot[]): Promise<Drawn> {
  try {
    const drawn = { spots, picture: await drawSpots(held.ground, spots, held.last) }
    held.last = drawn
    return drawn
  } catch (error) {
    // What failed is tried again.
    const wanted = JSON.stringify(spots)
    held.drawn = held.drawn.filter((each) => each.spots !== wanted)
    throw error
  }
}
