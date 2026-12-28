import type { Pixels } from './color/grid'
import type { Rect, Size } from './photo-edit'
import { type Point, pointOf, type Projection } from './projection'

/*
 * Where a magnifier lies on a photo that is shown smaller than its pixels, and what it shows first.
 */

/** How wide it is at most, and how far from the edges and from what it enlarges, in pixels of the page. */
export const MOST = 240
const EDGE = 12
const APART = 20

/** A magnifier as wide as high. */
export interface Box {
  left: number
  top: number
  side: number
}

/**
 * Where a magnifier lies in a `pane` that enlarges what is around a `spot` in it, which is shown at `part` of its pixels:
 * beside that, on the side with more room, and as large as leaves it uncovered.
 */
export function boxFor(spot: Point, pane: Size, part: number): Box {
  const room = (at: number, length: number) => Math.max(at, length - at) - EDGE - APART
  const isBeside = room(spot.x, pane.width) >= room(spot.y, pane.height)
  const most = Math.max(room(spot.x, pane.width), room(spot.y, pane.height)) / (1 + part / 2)
  const side = Math.max(Math.floor(Math.min(MOST, most, pane.width - 2 * EDGE, pane.height - 2 * EDGE)), 0)
  const away = (at: number, length: number) => {
    const apart = (side * part) / 2 + APART
    return at > length / 2 ? at - apart - side : at + apart
  }
  const along = (at: number, length: number) => Math.min(Math.max(at - side / 2, EDGE), length - side - EDGE)
  return isBeside
    ? { left: away(spot.x, pane.width), top: along(spot.y, pane.height), side }
    : { left: along(spot.x, pane.width), top: away(spot.y, pane.height), side }
}

/** How many places are looked at across and down, within which part of what shows. */
const PLACES = 13
const INNER = 0.8
/** How far around each, as a part of the longer side of the picture. */
const AROUND = 0.015
/** How much less a place in a corner counts than one in the middle. */
const LESS = 0.8

/**
 * The place with the most contrast near the middle of `rect`, a part of the frame that a crop is measured in, as parts of
 * the sides of the photo. `back` is the way from that frame to the photo, `picture` a small copy of its file.
 */
export function contrastPlace(picture: Pixels, back: Projection, size: Size, rect: Rect): Point {
  const steps = Array.from({ length: PLACES }, (_, index) => ((2 * index) / (PLACES - 1) - 1) * INNER)
  const places = steps.flatMap((down) =>
    steps.map((across) => {
      const at = { x: rect.left + ((1 + across) * rect.width) / 2, y: rect.top + ((1 + down) * rect.height) / 2 }
      const { x, y } = pointOf(back, at)
      const place = { x: x / size.width, y: y / size.height }
      return { place, worth: contrastAt(picture, place) * (1 - (LESS * (across ** 2 + down ** 2)) / 2) }
    }),
  )
  const middle = places[(places.length - 1) / 2]
  // Of an even photo it is the middle.
  return places.reduce((best, each) => (each.worth > best.worth ? each : best), middle).place
}

/** How much the light differs from pixel to pixel around a place: what is out of focus has little of that. */
function contrastAt({ data, width, height }: Pixels, { x, y }: Point): number {
  const reach = Math.max(1, Math.round(AROUND * Math.max(width, height)))
  // Each is compared with the next one, which the last has none of.
  const range = (part: number, length: number) => {
    const at = Math.min(Math.max(Math.floor(part * length), 0), length - 1)
    return [Math.max(at - reach, 0), Math.min(at + reach + 1, length - 1)]
  }
  const [[left, right], [top, bottom]] = [range(x, width), range(y, height)]
  const lightAt = (index: number) => 0.299 * data[index] + 0.587 * data[index + 1] + 0.114 * data[index + 2]
  let sum = 0
  for (let row = top; row < bottom; row += 1) {
    for (let column = left; column < right; column += 1) {
      const index = 4 * (row * width + column)
      const light = lightAt(index)
      sum += Math.abs(light - lightAt(index + 4)) + Math.abs(light - lightAt(index + 4 * width))
    }
  }
  return sum / Math.max((right - left) * (bottom - top), 1)
}
