import type { PhotoEdit } from '@/lib/api/schema.gen'

import { photoMatrix, type Size, turnedSize } from './photo-edit'
import { clamp, FIT, fitted, type Frame, type View } from './zoom'

export interface Point {
  x: number
  y: number
}

/** How a picture lies in the photo it was made from; spots in it go from 0 to 1, points in the photo are its pixels. */
export interface Cut extends Size {
  toPhoto: (spot: Point) => Point
  toPicture: (point: Point) => Point
}

/** All of a photo. */
export const wholeOf = ({ width, height }: Size): Cut => ({
  width,
  height,
  toPhoto: ({ x, y }) => ({ x: x * width, y: y * height }),
  toPicture: ({ x, y }) => ({ x: x / width, y: y / height }),
})

/** What an edit leaves of a photo of `size`. */
export function cutOf(edit: Pick<PhotoEdit, 'crop' | 'mirrored' | 'quarterTurns' | 'straighten'>, size: Size): Cut {
  const { crop } = edit
  const frame = turnedSize(size, edit.quarterTurns)
  const [a, b, c, d, left, top] = photoMatrix(edit, size)
  const determinant = a * d - b * c
  return {
    width: crop.width * frame.width,
    height: crop.height * frame.height,
    toPhoto: (spot) => {
      const x = (crop.left + spot.x * crop.width) * frame.width - left
      const y = (crop.top + spot.y * crop.height) * frame.height - top
      return { x: (d * x - c * y) / determinant, y: (a * y - b * x) / determinant }
    },
    toPicture: ({ x, y }) => ({
      x: ((a * x + c * y + left) / frame.width - crop.left) / crop.width,
      y: ((b * x + d * y + top) / frame.height - crop.top) / crop.height,
    }),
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
  const enlarged = (fitted(from.frame).width * view.scale) / from.cut.width
  return clamp({ scale: (enlarged * to.cut.width) / shown, ...to.cut.toPicture(from.cut.toPhoto(view)) }, to.frame)
}
