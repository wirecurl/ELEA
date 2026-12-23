import type { FacePlace } from '@/lib/api/schema.gen'

import { type Box, type Size, within } from './face-tags'

export interface Point {
  x: number
  y: number
}

/** A corner of a frame: which edges move with it. */
export interface Corner {
  x: 'left' | 'right'
  y: 'top' | 'bottom'
}

/** The shortest side of a frame, in parts of the photo; the server takes no smaller one. */
const MIN_SIDE = 0.005
/** The shortest side of a frame on the screen, so its corners can still be told apart. */
const MIN_PIXELS = 16
/** A frame put down by a tap or a key, in CSS pixels; a head is higher than wide. */
const TAPPED: Size = { width: 88, height: 110 }

const limit = (value: number, least: number, most: number) => Math.min(Math.max(value, least), Math.max(most, least))

/** The shortest sides of a frame on a photo shown at `photo`, in parts of it. */
const least = (photo: Size): Size => ({
  width: Math.min(1, Math.max(MIN_SIDE, MIN_PIXELS / photo.width)),
  height: Math.min(1, Math.max(MIN_SIDE, MIN_PIXELS / photo.height)),
})

/** The frame at least as large as it may be and moved into the photo. */
function fit(place: FacePlace, photo: Size): FacePlace {
  const min = least(photo)
  const width = limit(place.width, min.width, 1)
  const height = limit(place.height, min.height, 1)
  return { left: limit(place.left, 0, 1 - width), top: limit(place.top, 0, 1 - height), width, height }
}

const spot = ({ x, y }: Point, photo: Box): Point => ({
  x: limit((x - photo.left) / photo.width, 0, 1),
  y: limit((y - photo.top) / photo.height, 0, 1),
})

/** A frame around the face at `point`, as large on the screen as a head usually is, or smaller on a small photo. */
export function frameAt(point: Point, photo: Box): FacePlace {
  const scale = Math.min(1, photo.width / 3 / TAPPED.width, photo.height / 3 / TAPPED.height)
  const [width, height] = [(TAPPED.width * scale) / photo.width, (TAPPED.height * scale) / photo.height]
  const { x, y } = spot(point, photo)
  return fit({ left: x - width / 2, top: y - height / 2, width, height }, photo)
}

/** A frame in the middle of what `bounds` shows of the photo. */
export function frameInMiddle(photo: Box, bounds: Box): FacePlace {
  const shown = within(photo, bounds) ?? photo
  return frameAt({ x: shown.left + shown.width / 2, y: shown.top + shown.height / 2 }, photo)
}

/** The frame drawn from one point to another. */
export function frameBetween(from: Point, to: Point, photo: Box): FacePlace {
  const [start, end] = [spot(from, photo), spot(to, photo)]
  return fit(
    {
      left: Math.min(start.x, end.x),
      top: Math.min(start.y, end.y),
      width: Math.abs(start.x - end.x),
      height: Math.abs(start.y - end.y),
    },
    photo,
  )
}

/** The frame moved by so many CSS pixels, within the photo. */
export const moveFrame = (place: FacePlace, dx: number, dy: number, photo: Size): FacePlace =>
  fit({ ...place, left: place.left + dx / photo.width, top: place.top + dy / photo.height }, photo)

/** The frame with a corner moved by so many CSS pixels; the opposite corner stays. */
export function resizeFrame(place: FacePlace, corner: Corner, dx: number, dy: number, photo: Size): FacePlace {
  const min = least(photo)
  const [right, bottom] = [place.left + place.width, place.top + place.height]
  const [x, y] = [dx / photo.width, dy / photo.height]
  const left = corner.x === 'left' ? limit(place.left + x, 0, right - min.width) : place.left
  const top = corner.y === 'top' ? limit(place.top + y, 0, bottom - min.height) : place.top
  const width = corner.x === 'left' ? right - left : limit(place.width + x, min.width, 1 - left)
  const height = corner.y === 'top' ? bottom - top : limit(place.height + y, min.height, 1 - top)
  return fit({ left, top, width, height }, photo)
}

/** The frame grown or shrunk around its middle by so many CSS pixels. */
export const growFrame = (place: FacePlace, dx: number, dy: number, photo: Size): FacePlace =>
  fit(
    {
      left: place.left - dx / photo.width / 2,
      top: place.top - dy / photo.height / 2,
      width: place.width + dx / photo.width,
      height: place.height + dy / photo.height,
    },
    photo,
  )
