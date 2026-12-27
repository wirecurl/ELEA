import type { RetouchPiece, RetouchSpot } from '@/lib/api/schema.gen'
import type { Size } from '@/lib/photo-edit'
import { offLine } from '@/lib/stroke'

import { RADII } from './spots'

/*
 * Spots as they are drawn over a photo and moved in it. All places are parts of its longer side, as in the crate
 * `retouch`, whose rules `outlineOf` and `withPatchesMoved` follow.
 */

type Place = readonly number[]

/** From the smallest spot to the largest one. */
export const SPOT_SIZES = [1, 100] as const
export const NEW_SPOT_SIZE = 45

/** What a place is rounded to: a tenth of a pixel of a photo of 100 megapixels. */
const DIGITS = 1e5
const rounded = (value: number) => Math.round(value * DIGITS) / DIGITS

const STEPS = SPOT_SIZES[1] - SPOT_SIZES[0]
/** Each step is the same part larger than the one before. */
const GROWTH = Math.log(RADII[1] / RADII[0]) / STEPS

export const radiusOfSize = (size: number): number => rounded(RADII[0] * Math.exp((size - SPOT_SIZES[0]) * GROWTH))
export const sizeOfRadius = (radius: number): number => Math.round(SPOT_SIZES[0] + Math.log(radius / RADII[0]) / GROWTH)

/** The points of all of a stroke. */
export const strokeOf = ({ pieces }: RetouchSpot): number[][] =>
  pieces.flatMap(({ points }, index) => (index === 0 ? points : points.slice(1)))

const sum = ([x, y]: Place, [across, down]: Place): [number, number] => [x + across, y + down]
const far = ([x, y]: Place, [toX, toY]: Place) => Math.hypot(toX - x, toY - y)

/** What a piece shows, in its place. */
export const sourceOf = ({ points, from }: RetouchPiece): number[][] => points.map((point) => sum(point, from))

/** How far a place is from a stroke. */
export const offStroke = (place: Place, points: readonly Place[]): number =>
  points.length === 1
    ? far(place, points[0])
    : Math.min(...points.slice(1).map((point, index) => offLine(place, points[index], point)))

/** How far apart the places of an outline are beside a stroke, in radii, and around a point of it, in radians. */
const STEP = 0.3
const TURN = Math.PI / 16

/** Places so far beside a stroke, along one side of it and back along the other. */
function walk(points: readonly Place[], radius: number): Place[] {
  const turned = (at: Place, angle: number) => sum(at, [radius * Math.sin(angle), -radius * Math.cos(angle)])
  const arc = (at: Place, from: number, by: number) => {
    const steps = Math.max(1, Math.ceil(by / TURN))
    return Array.from({ length: steps }, (_, step) => turned(at, from + (by * (step + 1)) / steps))
  }
  const there = points.slice(1).map((to, index) => ({ from: points[index], to }))
  const back = there.map(({ from, to }) => ({ from: to, to: from })).toReversed()
  const ways = [...there, ...back]
    .filter(({ from, to }) => far(from, to) > 0)
    .map((way) => ({ ...way, angle: Math.atan2(way.to[1] - way.from[1], way.to[0] - way.from[0]) }))
  if (ways.length === 0) return arc(points[0], 0, 2 * Math.PI)
  return ways.flatMap(({ from, to, angle }, index) => {
    const steps = Math.ceil(far(from, to) / (STEP * radius))
    const beside = Array.from({ length: steps + 1 }, (_, step) =>
      turned(
        from.map((value, axis) => value + ((to[axis] - value) * step) / steps),
        angle,
      ),
    )
    const turn = ways[(index + 1) % ways.length].angle - angle
    const bend = turn - 2 * Math.PI * Math.floor(turn / (2 * Math.PI))
    // The other way it bends towards this side, where nothing is to go around.
    return bend < Math.PI + 1e-6 ? [...beside, ...arc(to, angle, bend)] : beside
  })
}

/**
 * The lines around all that is within `radius` of a stroke. There are several where it crosses itself; one that is
 * closed ends where it begins.
 */
export function outlineOf(points: readonly Place[], radius: number): Place[][] {
  const isBeside = (one: Place, other: Place) => far(one, other) < 2.1 * STEP * radius
  const lines: Place[][] = []
  for (const place of walk(points, radius).filter((each) => offStroke(each, points) >= radius * 0.999)) {
    const line = lines.at(-1)
    const last = line?.at(-1)
    // On the inner side of a bend a little is left out, across which the line goes on.
    if (line && last && isBeside(last, place)) line.push(place)
    else lines.push([place])
  }
  // The walk comes back to where it began.
  const [first, last] = [lines[0], lines.at(-1)]
  const end = last?.at(-1)
  if (!last || !end || !isBeside(end, first[0])) return lines
  if (first === last) return [[...first, first[0]]]
  return [...lines.slice(1, -1), [...last, ...first]]
}

/**
 * The place of a stroke nearest to its middle that `isSeen`, and the piece it is in: where a spot is marked.
 * `undefined` when nothing of it is seen.
 */
export function middleOf(
  { pieces, radius }: RetouchSpot,
  isSeen: (place: Place) => boolean,
): { place: Place; from: Place } | undefined {
  let length = 0
  const places = pieces.flatMap(({ points, from }) =>
    points.flatMap((point, index) => {
      if (index === 0) return [{ place: point, from, at: length }]
      const [before, start] = [points[index - 1], length]
      length += far(before, point)
      const steps = Math.max(1, Math.ceil(far(before, point) / radius))
      return Array.from({ length: steps }, (_, step) => {
        const part = (step + 1) / steps
        const place = before.map((value, axis) => value + part * (point[axis] - value))
        return { place, from, at: start + part * (length - start) }
      })
    }),
  )
  const off = ({ at }: { at: number }) => Math.abs(at - length / 2)
  return places.filter(({ place }) => isSeen(place)).toSorted((one, other) => off(one) - off(other))[0]
}

const sidesOf = ({ width, height }: Size) => [width, height].map((side) => side / Math.max(width, height))
const limited = (value: number, least: number, most: number) => Math.min(Math.max(value, least), most)

/** The nearest place in a photo of `size` pixels. */
export const inPhoto = (place: Place, size: Size): number[] =>
  sidesOf(size).map((side, axis) => limited(place[axis], 0, side))

/** A stroke as much further on, as far as its points stay in a photo of `size` pixels. */
export function movedStroke(points: readonly Place[], by: Place, size: Size): number[][] {
  const way = sidesOf(size).map((side, axis) => {
    const places = points.map((point) => point[axis])
    return limited(by[axis], Math.min(0, -Math.min(...places)), Math.max(0, side - Math.max(...places)))
  })
  return points.map((point) => sum(point, way).map(rounded))
}

/** How many radii a patch is away at least, but for what rounding takes. */
const NEAREST = 2
const TOLERANCE = 1e-6

/**
 * The spot with all its patches as much further on, as far as they stay in a photo of `size` pixels; `undefined` when
 * one of them would be too close to it.
 */
export function withPatchesMoved(spot: RetouchSpot, by: Place, size: Size): RetouchSpot | undefined {
  const { pieces, radius } = spot
  const way = sidesOf(size).map((side, axis) => {
    const rooms = pieces.map(({ points, from }) => {
      const places = points.map((point) => point[axis])
      const [low, high] = [Math.max(0, Math.min(...places) - radius), Math.min(side, Math.max(...places) + radius)]
      return [-low - from[axis], side - high - from[axis]]
    })
    // What came from another app may reach over an edge.
    const least = Math.min(0, Math.max(...rooms.map(([down]) => down)))
    const most = Math.max(0, Math.min(...rooms.map(([, up]) => up)))
    return limited(by[axis], least, most)
  })
  const moved = pieces.map((piece) => ({ ...piece, from: sum(piece.from, way).map(rounded) }))
  const isClose = moved.some(({ from }) => Math.hypot(from[0], from[1]) < NEAREST * radius - TOLERANCE)
  return isClose ? undefined : { ...spot, pieces: moved }
}
