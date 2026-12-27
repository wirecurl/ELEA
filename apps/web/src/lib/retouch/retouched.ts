import type { RetouchSpot } from '@/lib/api/schema.gen'
import { drawnIn, sizeOf, type Source } from '@/lib/color/painter'
import type { Rect } from '@/lib/photo-edit'

import type { Drawing } from './module'
import { requestSpots } from './requests'
import { NO_SPOTS } from './spots'

/** The colours of a file that a canvas can hold. */
const COLOURS: CanvasRenderingContext2DSettings = { colorSpace: 'display-p3' }

/** So many pictures of a photo are kept, for going back and forth between its edits. */
const KEPT = 4

interface Kept {
  spots: string
  picture: Promise<HTMLCanvasElement>
}
const kept = new WeakMap<Source, readonly Kept[]>()

/**
 * Draws spots on the canvas that has what they are to be drawn `within` of the photo, all in its pixels. `readBeyond`
 * gives what else of it that takes.
 */
export async function drawSpots(
  context: CanvasRenderingContext2D,
  drawing: Drawing,
  readBeyond: (area: Rect) => ImageData,
): Promise<void> {
  const { left, top, width, height } = drawing.within
  let colorSpace: PredefinedColorSpace = 'srgb'
  const parts = await requestSpots(drawing, (area) => {
    const [x, y] = [area.left - left, area.top - top]
    const isWithin = x >= 0 && y >= 0 && x + area.width <= width && y + area.height <= height
    const picture = isWithin ? context.getImageData(x, y, area.width, area.height) : readBeyond(area)
    // Not every browser has a canvas of the colours that were asked for.
    colorSpace = picture.colorSpace
    return { area, data: new Uint8ClampedArray(picture.data) }
  })
  for (const { area, data } of parts) {
    context.putImageData(new ImageData(data, area.width, area.height, { colorSpace }), area.left - left, area.top - top)
  }
}

async function draw(source: Source, spots: readonly RetouchSpot[]): Promise<HTMLCanvasElement> {
  const size = sizeOf(source)
  const picture = drawnIn(source, size, COLOURS)
  const context = picture.getContext('2d')
  if (!context) throw new Error('no canvas for the spots')
  await drawSpots(context, { spots, size, within: { left: 0, top: 0, ...size } }, () => {
    throw new Error('there is nothing beyond the photo')
  })
  return picture
}

/** The photo in a picture with its spots, if there are any. */
export const withSpots = async <S extends Source>(source: S, spots: readonly RetouchSpot[] = NO_SPOTS) =>
  spots.length > 0 ? retouched(source, spots) : source

function retouched(source: Source, spots: readonly RetouchSpot[]): Promise<HTMLCanvasElement> {
  const wanted = JSON.stringify(spots)
  const others = (kept.get(source) ?? []).filter((each) => each.spots !== wanted)
  const known = kept.get(source)?.find((each) => each.spots === wanted)
  const entry = known ?? { spots: wanted, picture: draw(source, spots) }
  kept.set(source, [entry, ...others].slice(0, KEPT))
  // What failed is tried again.
  entry.picture.catch(() => kept.set(source, kept.get(source)?.filter((each) => each !== entry) ?? []))
  return entry.picture
}
