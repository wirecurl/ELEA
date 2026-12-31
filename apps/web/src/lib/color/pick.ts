import { MAX_AMOUNT } from '@/lib/adjustments'
import type { Adjustments, TintRange } from '@/lib/api/schema.gen'

import { type Aim, oklab } from './color'
import { aimAt, balanced, balancing } from './develop'
import { LEVELS } from './grid'
import { apply, luminance, type Rgb, type Space, TO_WORKING } from './space'
import { DARK as TINTLESS, tintOf } from './tint'

/** How far a patch reaches around the place that was tapped, as a part of the longer side. */
const REACH = 1 / 150
const LEAST_REACH = 2
/** Above this a channel may have been brighter than the file can say. */
const BLOWN = 252
/** Pixels further from the middle one than so many times what half of them are belong to something else. */
const APART = 2.5
/** The light of a patch below which its colour is more that of the JPEG than of what is there. */
const DARK = 0.015
/** The colour, over its lightness in Oklab, that white balance may leave to something for that to count as grey. */
const LEFT = 0.02
/** The tolerance of a colour range to begin with. With less, dark skin loses more than light skin. */
export const NEW_TOLERANCE = 40

/** The pixels of a photo that count for a place in it. */
export interface Patch {
  left: number
  top: number
  width: number
  height: number
}

/** Why nothing can be picked from a patch; in the last case white balance cannot make it grey. */
export type Unpicked = 'tooBright' | 'tooDark' | 'tooColourful'

/** Around a place, in parts of the longer side of a photo with so many pixels; `undefined` beside it. */
export function patchAround([x, y]: readonly number[], size: { width: number; height: number }): Patch | undefined {
  const long = Math.max(size.width, size.height)
  const [column, row] = [x * long, y * long]
  if (!(column >= 0 && row >= 0 && column < size.width && row < size.height)) return undefined
  const reach = Math.max(Math.round(long * REACH), LEAST_REACH)
  const along = (at: number, side: number) => {
    const from = Math.max(Math.trunc(at) - reach, 0)
    return [from, Math.min(Math.trunc(at) + reach + 1, side) - from]
  }
  const [[left, width], [top, height]] = [along(column, size.width), along(row, size.height)]
  return { left, top, width, height }
}

/**
 * The temperature and the tint, in whole steps, with which what lies in a patch of a photo becomes grey, or why there are
 * none. `pixels` are those of the patch, RGBA in `space`, and the temperature may be `most`.
 */
export function whiteOf(
  pixels: Uint8ClampedArray,
  space: Space,
  most = MAX_AMOUNT,
): { temperature: number; tint: number } | { unpicked: Unpicked } {
  const color = colorOf(pixels, space, BLOWN)
  if (!color) return { unpicked: 'tooBright' }
  if (luminance(color) < DARK) return { unpicked: 'tooDark' }
  const within = (amount: number, end: number) => away(Math.min(Math.max(amount, -end), end))
  const [warmer, redder] = balancing(color)
  const [temperature, tint] = [within(warmer, most), within(redder, MAX_AMOUNT)]
  const [lightness, a, b] = oklab(balanced(color, temperature, tint))
  return Math.hypot(a, b) > LEFT * lightness ? { unpicked: 'tooColourful' } : { temperature, tint }
}

/**
 * The colour ranges that change what lies in a patch of a photo with these settings; `undefined` where that is grey.
 * `pixels` are those of the patch, RGBA in `space`.
 */
export function aimOf(pixels: Uint8ClampedArray, space: Space, adjustments: Adjustments): Aim | undefined {
  // What is as vivid as the file can be still has its hue.
  const color = colorOf(pixels, space, 255)
  return color && aimAt(adjustments, color)
}

/**
 * The range of colours around that of what lies in a patch of a photo, or why there is none. `pixels` are those of the
 * patch, RGBA in `space`.
 */
export function rangeOf(pixels: Uint8ClampedArray, space: Space): TintRange | { unpicked: Unpicked } {
  // White is a colour, too, and what is as vivid as the file can be still has its hue.
  const color = colorOf(pixels, space, 255)
  if (!color) return { unpicked: 'tooBright' }
  if (oklab(color)[0] < TINTLESS) return { unpicked: 'tooDark' }
  const [red, yellow] = tintOf(color).map((part) => away(part * 1000) / 10)
  return { red, yellow, tolerance: NEW_TOLERANCE }
}

/** The nearest whole number, of two the one further from 0, and never -0. */
const away = (value: number) => Math.sign(value) * Math.round(Math.abs(value)) + 0

/**
 * The colour of most of a patch, in linear light of the working space, by its pixels with no channel above `most`;
 * `undefined` when half of them have one.
 */
function colorOf(pixels: Uint8ClampedArray, space: Space, most: number): Rgb | undefined {
  const known: Rgb[] = []
  for (let at = 0; at < pixels.length; at += 4) {
    const [red, green, blue] = [pixels[at], pixels[at + 1], pixels[at + 2]]
    if (Math.max(red, green, blue) <= most) known.push([red, green, blue])
  }
  if (known.length * 2 <= pixels.length / 4) return undefined
  const [red, green, blue] = [0, 1, 2].map((channel) => middleOf(known.map((pixel) => pixel[channel])))
  const off = known.map(([r, g, b]) => Math.abs(r - red) + Math.abs(g - green) + Math.abs(b - blue))
  const apart = Math.max(middleOf(off), 1) * APART
  const near = known.filter((_, index) => off[index] <= apart)
  const mean = (channel: 0 | 1 | 2) => near.reduce((sum, pixel) => sum + LEVELS[pixel[channel]], 0) / near.length
  return apply(TO_WORKING[space], [mean(0), mean(1), mean(2)])
}

/** The value in the middle of some, of which there is one at least. */
const middleOf = (values: readonly number[]) => values.toSorted((a, b) => a - b)[Math.trunc(values.length / 2)]
