/** A rectangle in CSS pixels; an alias, unlike an interface, can be a `style`. */
export type Box = {
  left: number
  top: number
  width: number
  height: number
}

export interface Size {
  width: number
  height: number
}

/** Whether the edit of a photo cut the face off the picture altogether; its place in it is empty then. */
export const isCutAway = ({ width, height }: Size): boolean => width <= 0 || height <= 0

/** Faces as they are read: from left to right, and from the top where they are above one another. */
export const inReadingOrder = <T extends { left: number; top: number }>(faces: readonly T[]): T[] =>
  faces.toSorted((one, other) => one.left - other.left || one.top - other.top)

/** A face to put a tag at: where its frame is, how large the tag is, and whose turn it is where room is short. */
export interface Tagged {
  id: string
  frame: Box
  tag: Size
  /** Lower comes first. */
  rank: number
}

/** The room between a frame and its tag. */
const GAP = 6
/** A tag that would cover more than this share of itself with other faces is left out. */
const TOLERATED = 0.12
/** A tag that would cover more than this share of its own face is left out, as on the small faces of a crowd. */
const COVERED = 0.3
/** What it costs a tag to cover a part of its own face, as a share of covering another. */
const OWN = 0.25
/** What each step down the order of preferred places costs, as a share of the tag. */
const PREFERENCE = 0.01

const right = (box: Box) => box.left + box.width
const bottom = (box: Box) => box.top + box.height

/** The area both cover. */
export function shared(one: Box, other: Box): number {
  const width = Math.min(right(one), right(other)) - Math.max(one.left, other.left)
  const height = Math.min(bottom(one), bottom(other)) - Math.max(one.top, other.top)
  return width > 0 && height > 0 ? width * height : 0
}

/** The part of `box` within `bounds`, or `undefined` when nothing of it is. */
export function within(box: Box, bounds: Box): Box | undefined {
  const left = Math.max(box.left, bounds.left)
  const top = Math.max(box.top, bounds.top)
  const width = Math.min(right(box), right(bounds)) - left
  const height = Math.min(bottom(box), bottom(bounds)) - top
  return width > 0 && height > 0 ? { left, top, width, height } : undefined
}

/** A face's place, in parts of the photo as displayed, in the pixels the photo takes. */
export const onPhoto = (place: Box, photo: Box): Box => ({
  left: photo.left + place.left * photo.width,
  top: photo.top + place.top * photo.height,
  width: place.width * photo.width,
  height: place.height * photo.height,
})

/** `box` moved into `bounds`, at their start where it is larger. */
const pushedInto = (box: Box, bounds: Box): Box => ({
  ...box,
  left: Math.max(bounds.left, Math.min(box.left, right(bounds) - box.width)),
  top: Math.max(bounds.top, Math.min(box.top, bottom(bounds) - box.height)),
})

/** The places for a tag, the preferred first: under the face, over it, beside it, and at the foot of its frame. */
function candidates(frame: Box, { width, height }: Size): Box[] {
  const centre = frame.left + (frame.width - width) / 2
  const under = bottom(frame) + GAP
  const over = frame.top - GAP - height
  const middle = frame.top + (frame.height - height) / 2
  const at = (left: number, top: number): Box => ({ left, top, width, height })
  return [
    at(centre, under),
    at(centre, over),
    at(frame.left, under),
    at(right(frame) - width, under),
    at(frame.left, over),
    at(right(frame) - width, over),
    at(right(frame) + GAP, middle),
    at(frame.left - GAP - width, middle),
    at(centre, bottom(frame) - GAP - height),
  ]
}

/** Where the tag of a single face goes within `bounds`: under it, or over it at the foot of `bounds`. */
export function tagBeside(frame: Box, tag: Size, bounds: Box): Box {
  const places = candidates(frame, tag).slice(0, 2)
  const [under = pushedInto({ ...frame, ...tag }, bounds)] = places
  return pushedInto(places.find((box) => bottom(box) <= bottom(bounds) && box.top >= bounds.top) ?? under, bounds)
}

/**
 * Where the tags of the faces go within `bounds`: near their faces, never over one another and hardly over other
 * faces. A face whose tag finds no such place is missing from the answer, as in a crowd; its frame has to do.
 */
export function placeTags(faces: readonly Tagged[], bounds: Box): Map<string, Box> {
  const placed = new Map<string, Box>()
  const order = [...faces].sort(
    (one, other) =>
      one.rank - other.rank || other.frame.width * other.frame.height - one.frame.width * one.frame.height,
  )
  for (const { id, frame, tag } of order) {
    const area = tag.width * tag.height
    if (area === 0 || tag.width > bounds.width || tag.height > bounds.height) continue
    let best: { box: Box; cost: number } | undefined
    for (const [index, candidate] of candidates(frame, tag).entries()) {
      const box = pushedInto(candidate, bounds)
      if ([...placed.values()].some((other) => shared(box, other) > 0)) continue
      const others = faces.reduce((sum, face) => (face.id === id ? sum : sum + shared(box, face.frame)), 0)
      const own = shared(box, frame)
      if (others > area * TOLERATED || own > frame.width * frame.height * COVERED) continue
      const cost = others + own * OWN + index * PREFERENCE * area
      if (!best || cost < best.cost) best = { box, cost }
    }
    if (best) placed.set(id, best.box)
  }
  return placed
}
