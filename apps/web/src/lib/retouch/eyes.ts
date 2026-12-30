import type { RedEye } from '@/lib/api/schema.gen'
import { between, type Check, fields } from '@/lib/checks'
import type { Rect, Size } from '@/lib/photo-edit'

/*
 * Red pupils as they are stored. What the numbers mean and their limits are defined in the protocol crate (`eyes.rs`).
 */

/** From which `editing` of its server on red eyes of a photo can be darkened. */
export const EYES_SINCE = 11

export const NO_EYES: readonly RedEye[] = []

export const MAX_EYES = 100
export const EYE_RADII = [0.0002, 0.05] as const
const LEAST = [0.1, 20] as const

/** An eye with its fields always in the same order. */
export const tidyEye = ({ at, radius, least }: RedEye): RedEye => ({ at, radius, least })

export const sameEyes = (a = NO_EYES, b = NO_EYES): boolean =>
  a === b || JSON.stringify(a.map(tidyEye)) === JSON.stringify(b.map(tidyEye))

const isPlace: Check = (value) => Array.isArray(value) && value.length === 2 && value.every(Number.isFinite)
const isEye = fields({ at: isPlace, radius: between(...EYE_RADII), least: between(...LEAST) }, [
  'at',
  'radius',
  'least',
])

/** Whether this version knows everything about these eyes. */
export const areEyes = (eyes: readonly RedEye[]): boolean => eyes.length <= MAX_EYES && eyes.every(isEye)

/** How far apart two places are. */
export const apart = ([x, y]: readonly number[], [toX, toY]: readonly number[]): number => Math.hypot(toX - x, toY - y)

/** Whether two are of the same pupil, which is never darkened twice. */
export const areOfOne = (one: RedEye, other: RedEye): boolean =>
  apart(one.at, other.at) < Math.max(one.radius, other.radius) / 2

/** All that drawing an eye may change of a photo of `size` pixels, and maybe a little more. */
export function areaOf({ at: [x, y], radius }: RedEye, { width, height }: Size): Rect {
  const long = Math.max(width, height)
  const [left, top] = [x, y].map((middle) => Math.floor((middle - radius) * long))
  const [right, bottom] = [x, y].map((middle) => Math.ceil((middle + radius) * long))
  return { left, top, width: right - left, height: bottom - top }
}
