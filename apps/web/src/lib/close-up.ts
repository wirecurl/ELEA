import type { CropArea } from './api/schema.gen'
import { type Draft, mostEnlarged, type Rect, type Size, wayBackOf } from './photo-edit'
import { pointOf } from './projection'
import { type Frame, placement, type View } from './zoom'

/*
 * What an editor shows of a photo that is enlarged beyond its preview: a part of it, read from the file in the pixels
 * the screen has for it.
 */

/** How many times as long and as high a part is read as shows, so that not every move has it read again. */
const AROUND = 1.3
/** By how much pixels may be enlarged before that shows. */
const ENLARGED = 1.1
/** The most pixels of a part, and of one side of it: graphics cards take no longer ones. */
const MOST_PIXELS = 8_000_000
const MOST_SIDE = 4096

/** A part of the frame that a crop is measured in, and how many pixels of the screen show one of the photo. */
export interface Sight {
  rect: Rect
  scale: number
}

/** What the pane of `frame` shows of a crop that is shown so, at `scale` pixels of the screen for one of the photo. */
export function sightOf(view: View, frame: Frame, crop: Rect, scale: number): Sight {
  const { left, top, width, height } = placement(view, frame)
  const [x, y] = [crop.width / width, crop.height / height]
  const from = { x: Math.max(-left, 0) * x, y: Math.max(-top, 0) * y }
  const to = { x: Math.min(frame.width - left, width) * x, y: Math.min(frame.height - top, height) * y }
  const rect = { left: crop.left + from.x, top: crop.top + from.y, width: to.x - from.x, height: to.y - from.y }
  return { rect, scale }
}

/** With some more of the crop around it. */
export function grown({ rect, scale }: Sight, crop: Rect): Sight {
  const side = (start: number, length: number, first: number, whole: number) => {
    const more = Math.min(length * AROUND, whole)
    const middle = start + length / 2
    return [Math.min(Math.max(middle - more / 2, first), first + whole - more), more]
  }
  const [left, width] = side(rect.left, rect.width, crop.left, crop.width)
  const [top, height] = side(rect.top, rect.height, crop.top, crop.height)
  return { rect: { left, top, width, height }, scale }
}

/** For the rounding of what is the same place. */
const NEARLY = 0.01

const contains = (outer: Rect, inner: Rect) =>
  inner.left >= outer.left - NEARLY &&
  inner.top >= outer.top - NEARLY &&
  inner.left + inner.width <= outer.left + outer.width + NEARLY &&
  inner.top + inner.height <= outer.top + outer.height + NEARLY

/** Whether what was found for `held` is as good for `wanted`. */
export const serves = (held: Sight, wanted: Sight): boolean =>
  contains(held.rect, wanted.rect) && wanted.scale <= held.scale * ENLARGED

/** A part of a photo, whose sides go from 0 to 1, and the pixels to read it in. */
export interface Cut {
  area: CropArea
  pixels: Size
}

/** What to read of a photo for a sight of it; nothing while its `preview` of so many pixels will do. */
export function cutFor({ rect, scale }: Sight, draft: Draft, size: Size, preview: Size): Cut | undefined {
  const wanted = scale * mostEnlarged(draft, size, rect)
  if (size.width <= preview.width || wanted * size.width <= preview.width * ENLARGED) return undefined
  const back = wayBackOf(draft, size)
  const { left, top, width, height } = rect
  const corners = [left, left + width].flatMap((x) => [top, top + height].map((y) => pointOf(back, { x, y })))
  /** Whole pixels of the photo. */
  const span = (places: number[], length: number) => {
    const first = Math.min(Math.max(Math.floor(Math.min(...places)), 0), length - 1)
    return [first, Math.min(Math.max(Math.ceil(Math.max(...places)), first + 1), length) - first]
  }
  const [x, across] = span(
    corners.map((corner) => corner.x),
    size.width,
  )
  const [y, down] = span(
    corners.map((corner) => corner.y),
    size.height,
  )
  const part = Math.min(1, wanted, Math.sqrt(MOST_PIXELS / (across * down)), MOST_SIDE / Math.max(across, down))
  return {
    area: { left: x / size.width, top: y / size.height, width: across / size.width, height: down / size.height },
    pixels: { width: Math.max(1, Math.round(across * part)), height: Math.max(1, Math.round(down * part)) },
  }
}
