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

/** A part of a photo that is read in as many pixels as all of it would have in `whole`. */
export interface Cut {
  whole: Size
  pixels: Rect
  /** The same with the sides of the photo from 0 to 1. */
  area: CropArea
}

/** What to read of a photo for a sight of it; nothing if there is a `preview` of so many pixels and that will do. */
export function cutFor({ rect, scale }: Sight, draft: Draft, size: Size, preview?: Size): Cut | undefined {
  const wanted = scale * mostEnlarged(draft, size, rect)
  if (preview && (size.width <= preview.width || wanted * size.width <= preview.width * ENLARGED)) return undefined
  const back = wayBackOf(draft, size)
  const corners = [rect.left, rect.left + rect.width].flatMap((x) =>
    [rect.top, rect.top + rect.height].map((y) => pointOf(back, { x, y })),
  )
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
  const whole = { width: Math.round(size.width * part), height: Math.round(size.height * part) }
  /** The whole pixels that have those of the photo. */
  const rescaled = (first: number, length: number, from: number, to: number) => {
    const start = Math.floor((first * to) / from)
    return [start, Math.min(Math.ceil(((first + length) * to) / from) - start, MOST_SIDE)]
  }
  const [left, width] = rescaled(x, across, size.width, whole.width)
  const [top, height] = rescaled(y, down, size.height, whole.height)
  const pixels = { left, top, width, height }
  return { whole, pixels, area: partOf(whole, pixels) }
}

/** A part of a photo with the sides of that from 0 to 1. */
export const partOf = (whole: Size, { left, top, width, height }: Rect): CropArea => ({
  left: left / whole.width,
  top: top / whole.height,
  width: width / whole.width,
  height: height / whole.height,
})
