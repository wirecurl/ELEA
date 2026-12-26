import type { PhotoEdit } from '@/lib/api/schema.gen'

import { type Lying, lyingOf, type Size, turnedSize, wayBackOf } from './photo-edit'
import { enlargement, type Point, pointOf } from './projection'
import { clamp, FIT, fitted, type Frame, type View } from './zoom'

/** How a picture lies in the photo it was made from; spots in it go from 0 to 1, points in the photo are its pixels. */
export interface Cut extends Size {
  toPhoto: (spot: Point) => Point
  toPicture: (point: Point) => Point
  /** How much larger than elsewhere the picture shows what is at a point of the photo, by its perspective. */
  enlargement: (point: Point) => number
}

/** All of a photo. */
export const wholeOf = ({ width, height }: Size): Cut => ({
  width,
  height,
  toPhoto: ({ x, y }) => ({ x: x * width, y: y * height }),
  toPicture: ({ x, y }) => ({ x: x / width, y: y / height }),
  enlargement: () => 1,
})

/** What an edit leaves of a photo of `size`. */
export function cutOf(edit: Lying & Pick<PhotoEdit, 'crop'>, size: Size): Cut {
  const { crop } = edit
  const frame = turnedSize(size, edit.quarterTurns)
  const [there, back] = [lyingOf(edit, size), wayBackOf(edit, size)]
  return {
    width: crop.width * frame.width,
    height: crop.height * frame.height,
    toPhoto: ({ x, y }) =>
      pointOf(back, { x: (crop.left + x * crop.width) * frame.width, y: (crop.top + y * crop.height) * frame.height }),
    toPicture: (point) => {
      const { x, y } = pointOf(there, point)
      return { x: (x / frame.width - crop.left) / crop.width, y: (y / frame.height - crop.top) / crop.height }
    },
    enlargement: (point) => enlargement(there, point),
  }
}

/** A picture in the pane it is shown in. */
export interface Placed {
  cut: Cut
  frame: Frame
}

/**
 * The view of one picture of a photo that shows what `view` shows of another: the same part, as large, as far as the
 * picture has it. One that fits its pane stays so.
 */
export function viewBetween(view: View, from: Placed, to: Placed): View {
  if (view.scale <= 1) return FIT
  const shown = fitted(to.frame).width
  if (shown === 0) return FIT
  const point = from.cut.toPhoto(view)
  const enlarged = ((fitted(from.frame).width * view.scale) / from.cut.width) * from.cut.enlargement(point)
  const scale = (enlarged * to.cut.width) / shown / to.cut.enlargement(point)
  return clamp({ scale, ...to.cut.toPicture(point) }, to.frame)
}
