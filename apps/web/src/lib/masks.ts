import type { Adjustments, BrightnessRange, Mask, MaskAdjustments, MaskCircle } from '@/lib/api/schema.gen'

import { MAX_AMOUNT, MAX_EXPOSURE, orNothing, withoutGaps } from './adjustments'
import { all, between, type Check, fields } from './checks'

/*
 * Masks as they are stored: what is neutral is left out. What the numbers mean and their limits are defined in the
 * protocol crate (`masks.rs`).
 */

/** What a mask can change, exposure in stops and the others from -100 to 100. */
export const MASK_AMOUNTS = [
  'exposure',
  'contrast',
  'highlights',
  'shadows',
  'whites',
  'blacks',
  'temperature',
  'tint',
  'saturation',
  'texture',
  'clarity',
  'dehaze',
] as const
export type MaskAmount = (typeof MASK_AMOUNTS)[number]

export const MAX_MASKS = 8
export const MAX_STROKES = 100
export const MAX_POINTS = 3000
export const MIN_GRADIENT = 0.001
export const CIRCLE_RADII = [0.005, 2] as const
export const BRUSH_RADII = [0.002, 0.25] as const
/** How far a point may lie from the upper left corner, either way. */
export const REACH = 3

/** The brightness of everything, which is no range. */
export const ALL_BRIGHTNESS: BrightnessRange = { low: 0, high: MAX_AMOUNT }

const tidyAmounts = (adjustments: MaskAdjustments): MaskAdjustments | undefined =>
  withoutGaps<MaskAdjustments>(Object.fromEntries(MASK_AMOUNTS.map((name) => [name, orNothing(adjustments[name])])))

const tidyCircle = ({ centre, radii, angle, feather }: MaskCircle): MaskCircle => ({
  centre,
  radii,
  ...(angle && { angle }),
  feather,
})

/** A mask without anything that is neutral, its fields always in the same order. */
export function tidyMask({ gradient, circle, strokes, inverted, brightness, color, adjustments = {} }: Mask): Mask {
  const amounts = tidyAmounts(adjustments)
  return {
    ...(gradient && { gradient: { from: gradient.from, to: gradient.to } }),
    ...(circle && { circle: tidyCircle(circle) }),
    ...(strokes?.length && {
      strokes: strokes.map(({ radius, softness, erases, points }) => ({
        radius,
        softness,
        ...(erases && { erases }),
        points,
      })),
    }),
    ...(inverted && { inverted }),
    ...(brightness && { brightness: { low: brightness.low, high: brightness.high } }),
    ...(color && { color: { red: color.red, yellow: color.yellow, tolerance: color.tolerance } }),
    ...(amounts && { adjustments: amounts }),
  }
}

export const sameMasks = (a: readonly Mask[] = [], b: readonly Mask[] = []): boolean =>
  a === b || JSON.stringify(a.map(tidyMask)) === JSON.stringify(b.map(tidyMask))

/** Whether a mask is more than strokes of a brush. */
export const hasShape = ({ gradient, circle }: Mask): boolean => Boolean(gradient ?? circle)

/** Those of `masks` that change something. */
export const activeMasks = (masks: readonly Mask[] = []): Mask[] =>
  masks.filter(({ adjustments = {} }) => MASK_AMOUNTS.some((name) => adjustments[name]))

/** The light and colour of a photo that has `photo` where all of a mask is. No slider gets past its end. */
export function withMask(photo: Adjustments, { adjustments = {} }: Mask): Adjustments {
  const sum = (name: MaskAmount) => {
    const most = name === 'exposure' ? MAX_EXPOSURE : MAX_AMOUNT
    return Math.min(Math.max((photo[name] ?? 0) + (adjustments[name] ?? 0), -most), most)
  }
  return { ...photo, ...Object.fromEntries(MASK_AMOUNTS.map((name) => [name, sum(name)])) }
}

const isPair =
  (check: Check): Check =>
  (value) =>
    Array.isArray(value) && value.length === 2 && value.every(check)

const part = between(0, MAX_AMOUNT)
const amount = between(-MAX_AMOUNT, MAX_AMOUNT)
const place = isPair(between(-REACH, REACH))
const maskFields = fields({
  gradient: fields({ from: place, to: place }, ['from', 'to']),
  circle: fields({ centre: place, radii: isPair(between(...CIRCLE_RADII)), angle: between(-180, 180), feather: part }, [
    'centre',
    'radii',
    'feather',
  ]),
  strokes: (value) =>
    Array.isArray(value) &&
    value.length <= MAX_STROKES &&
    value.every(
      fields(
        {
          radius: between(...BRUSH_RADII),
          softness: part,
          erases: (erases) => typeof erases === 'boolean',
          points: (points) => Array.isArray(points) && points.length > 0 && points.every(place),
        },
        ['radius', 'softness', 'points'],
      ),
    ),
  inverted: (value) => typeof value === 'boolean',
  brightness: fields({ low: part, high: part }, ['low', 'high']),
  color: fields({ red: amount, yellow: amount, tolerance: part }, ['red', 'yellow', 'tolerance']),
  adjustments: fields({
    ...all(MASK_AMOUNTS, amount),
    exposure: between(-MAX_EXPOSURE, MAX_EXPOSURE),
  }),
})

/** Whether this version knows everything about these masks. */
export const areMasks = (masks: readonly Mask[]): boolean =>
  masks.length <= MAX_MASKS &&
  masks.every(maskFields) &&
  masks.every(
    ({ gradient, circle, strokes }) =>
      [gradient, circle].filter(Boolean).length <= 1 && Boolean(gradient ?? circle ?? strokes?.length),
  ) &&
  masks.flatMap(({ strokes = [] }) => strokes).reduce((count, { points }) => count + points.length, 0) <= MAX_POINTS
