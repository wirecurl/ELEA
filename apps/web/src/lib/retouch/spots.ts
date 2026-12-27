import type { RetouchSpot } from '@/lib/api/schema.gen'
import { between, type Check, fields } from '@/lib/checks'

/*
 * Spots as they are stored. What the numbers mean and their limits are defined in the protocol crate (`retouch.rs`);
 * whether spots lie in their photo is looked at where they are drawn.
 */

export const NO_SPOTS: readonly RetouchSpot[] = []

export const MAX_SPOTS = 100
const MAX_PIECES = 200
const RADII = [0.002, 0.05] as const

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
export const areSpots = (spots: readonly RetouchSpot[]): boolean =>
  spots.length <= MAX_SPOTS && spots.every(isSpot) && spots.flatMap(({ pieces }) => pieces).length <= MAX_PIECES
