import type { RetouchSpot } from '@/lib/api/schema.gen'
import { between, type Check, fields } from '@/lib/checks'

/*
 * Spots as they are stored. What the numbers mean and their limits are defined in the protocol crate (`retouch.rs`);
 * whether spots lie in their photo is looked at where they are drawn.
 */

export const NO_SPOTS: readonly RetouchSpot[] = []

export const MAX_SPOTS = 100
const MAX_PIECES = 200
/** The most points of all spots of a photo together, and how long their strokes are at most, one after the other. */
const MAX_POINTS = 3000
const MAX_LENGTH = 20
export const RADII = [0.002, 0.05] as const
/** From which misfit on a person should look at what a patch does, as in the crate `retouch`. */
export const POOR = 8 / 255

/** A spot without what is neutral, its fields always in the same order. */
export const tidySpot = ({ radius, copies, pieces }: RetouchSpot): RetouchSpot => ({
  radius,
  ...(copies && { copies }),
  pieces: pieces.map(({ points, from }) => ({ points, from })),
})

export const sameSpots = (a = NO_SPOTS, b = NO_SPOTS): boolean =>
  a === b || JSON.stringify(a.map(tidySpot)) === JSON.stringify(b.map(tidySpot))

const isPlace: Check = (value) => Array.isArray(value) && value.length === 2 && value.every(Number.isFinite)
const isList =
  (check: Check): Check =>
  (value) =>
    Array.isArray(value) && value.length > 0 && value.every(check)
const isSpot = fields(
  {
    radius: between(...RADII),
    copies: (value) => typeof value === 'boolean',
    pieces: isList(fields({ points: isList(isPlace), from: isPlace }, ['points', 'from'])),
  },
  ['radius', 'pieces'],
)

/** Whether this version knows everything about these spots. */
export const areSpots = (spots: readonly RetouchSpot[]): boolean => spots.every(isSpot) && doFit(spots)

const lengthOf = (points: readonly number[][]) =>
  points.slice(1).reduce((sum, [x, y], index) => sum + Math.hypot(x - points[index][0], y - points[index][1]), 0)

const piecesOf = (spots: readonly RetouchSpot[]) => spots.flatMap(({ pieces }) => pieces)
const pointsOf = (spots: readonly RetouchSpot[]) => piecesOf(spots).reduce((sum, { points }) => sum + points.length, 0)

/** How many points another spot of a photo may have, none when it takes no more. */
export const roomBeside = (spots: readonly RetouchSpot[]): number =>
  spots.length < MAX_SPOTS ? Math.max(0, MAX_POINTS - pointsOf(spots)) : 0

/** Whether a photo may have all of these. */
export const doFit = (spots: readonly RetouchSpot[]): boolean =>
  spots.length <= MAX_SPOTS &&
  piecesOf(spots).length <= MAX_PIECES &&
  pointsOf(spots) <= MAX_POINTS &&
  piecesOf(spots).reduce((sum, { points }) => sum + lengthOf(points), 0) <= MAX_LENGTH
