import { PROCESS } from '@/lib/adjustments'
import type { Adjustments } from '@/lib/api/schema.gen'

import { type Aim, color, rangesAt } from './color'
import { type Cube, through } from './cube'
import { light, spline } from './curve'
import { exposed } from './exposure'
import { BUILT_IN_LOOKS } from './looks'
import {
  apply,
  decode,
  drawnIn,
  encode,
  inverse,
  luminance,
  type Matrix,
  notNegative,
  product,
  reach,
  type Rgb,
  type Space,
  TO_WORKING,
  WORKING_TO_CONES,
} from './space'

/** The change of temperature at the end of its slider, in reciprocal megakelvins. */
const TEMPERATURE = 130
/** What tint takes from green at the end of its slider, as a natural logarithm. */
const TINT = 0.25
/** The second radiation constant, in micrometres and megakelvins. */
const RADIATION = 0.014388
/** Where the cones of the Bradford transform see the most, in micrometres. */
const CONES: Rgb = [0.57, 0.54, 0.445]
/** A colour further out of sRGB than this is drawn through an imported look as if it were this close. */
const LEAST_REACH = 0.5

const FROM_WORKING: Record<Space, Matrix> = {
  srgb: inverse(TO_WORKING.srgb),
  'display-p3': inverse(TO_WORKING['display-p3']),
}

export type Develop = (color: Rgb) => Rgb

/**
 * The settings as a function from encoded colours of `space` to encoded colours of it. `imported` is the table of their
 * look when that is an imported one. `undefined` when the look is unknown or its table missing.
 */
export function develop(adjustments: Adjustments, space: Space, imported?: Cube): Develop | undefined {
  const settings = stage(adjustments)
  let looked: Develop | undefined
  if (adjustments.look) {
    const builtIn = adjustments.look.lut === undefined ? BUILT_IN_LOOKS.get(adjustments.look.name) : undefined
    if (builtIn) looked = stage(builtIn)
    else if (adjustments.look.lut !== undefined && imported) looked = (working) => throughTable(imported, working)
    else return undefined
  }
  const strength = (adjustments.look?.strength ?? 0) / 100
  const mix = (before: number, after: number) => {
    const start = encode(before)
    return decode(start + (encode(after) - start) * strength)
  }
  return ([red, green, blue]) => {
    let working = settings(apply(TO_WORKING[space], [decode(red), decode(green), decode(blue)]))
    if (looked) {
      const [r, g, b] = looked(working)
      working = [mix(working[0], r), mix(working[1], g), mix(working[2], b)]
    }
    const result = apply(FROM_WORKING[space], working)
    const [r, g, b] = drawnIn(result, ...reach(space, result))
    return [encode(r), encode(g), encode(b)]
  }
}

/** Settings without their look, in linear light of the working space. */
function stage(adjustments: Adjustments): Develop {
  const lit = beforeColors(adjustments)
  const colors = color(adjustments)
  return colors ? (given) => notNegative(colors(lit(given))) : lit
}

/** What they do before they change colours. */
function beforeColors(adjustments: Adjustments): Develop {
  const isBeforeCurve = adjustments.process === PROCESS
  const expose = isBeforeCurve ? exposed(adjustments.exposure ?? 0) : undefined
  const gain = gainOf(isBeforeCurve ? { ...adjustments, exposure: 0 } : adjustments)
  const bend = light(adjustments, gain ? Math.max(...apply(gain, [1, 1, 1])) : 1)
  const { red, green, blue } = adjustments.curves ?? {}
  const channels = [spline(red), spline(green), spline(blue)] as const
  const hasChannels = channels.some(Boolean)
  const along = (channel: 0 | 1 | 2, value: number) => {
    const curve = channels[channel]
    return curve ? decode(curve(encode(value))) : value
  }
  return (given) => {
    let working = notNegative(given)
    if (expose) working = expose(working)
    if (gain) working = notNegative(apply(gain, working))
    if (bend) working = keepingHue(working, bend)
    if (hasChannels) working = [along(0, working[0]), along(1, working[1]), along(2, working[2])]
    return working
  }
}

/** The ranges that change a colour of linear light under these settings; `undefined` for a grey. */
export const aimAt = (adjustments: Adjustments, working: Rgb): Aim | undefined =>
  rangesAt(beforeColors(adjustments)(working))

/** What exposure and white balance multiply light by, or `undefined` when they are neutral. */
function gainOf({ exposure = 0, temperature = 0, tint = 0 }: Adjustments): Matrix | undefined {
  if (exposure === 0 && temperature === 0 && tint === 0) return undefined
  const warmth = (temperature / 100) * TEMPERATURE * RADIATION
  const green = (tint / 100) * TINT
  const scaled = (row: 0 | 1 | 2, change: number): Rgb => {
    const [a, b, c] = WORKING_TO_CONES[row]
    const cone = Math.exp(change)
    return [a * cone, b * cone, c * cone]
  }
  const balance = product(inverse(WORKING_TO_CONES), [
    scaled(0, -warmth / CONES[0]),
    scaled(1, -warmth / CONES[1] - green),
    scaled(2, -warmth / CONES[2]),
  ])
  // White stays as bright as it was.
  const factor = 2 ** exposure / luminance(apply(balance, [1, 1, 1]))
  const row = ([a, b, c]: Rgb): Rgb => [a * factor, b * factor, c * factor]
  return [row(balance[0]), row(balance[1]), row(balance[2])]
}

/** The temperature and tint that turn a colour of linear light into a grey, however far that is. */
export function balancing(color: Rgb): readonly [temperature: number, tint: number] {
  const [long, middle, short] = apply(WORKING_TO_CONES, color).map((cone) => Math.log(Math.max(cone, Number.MIN_VALUE)))
  // For grey all cones are alike, and `gainOf` adds to the logarithm of each something in proportion to both.
  const warmth = (short - long) / (1 / CONES[2] - 1 / CONES[0])
  const green = middle - long - warmth * (1 / CONES[1] - 1 / CONES[0])
  return [(warmth / (TEMPERATURE * RADIATION)) * 100, (green / TINT) * 100]
}

/** A colour of linear light with a temperature and a tint. */
export function balanced(color: Rgb, temperature: number, tint: number): Rgb {
  const gain = gainOf({ temperature, tint })
  return gain ? apply(gain, color) : color
}

/** Bends the largest and the smallest channel, and keeps the middle one at its place between them. */
function keepingHue([red, green, blue]: Rgb, bend: (value: number) => number): Rgb {
  const [high, low] = [Math.max(red, green, blue), Math.min(red, green, blue)]
  const bentHigh = bend(high)
  if (high <= low) return [bentHigh, bentHigh, bentHigh]
  const bentLow = bend(low)
  const scale = (bentHigh - bentLow) / (high - low)
  return [bentLow + (red - low) * scale, bentLow + (green - low) * scale, bentLow + (blue - low) * scale]
}

/**
 * The table holds sRGB only. A colour outside goes through it from as close as it gets on the way to its grey, and the
 * same way back out.
 */
function throughTable(cube: Cube, working: Rgb): Rgb {
  const outside = apply(FROM_WORKING.srgb, working)
  const [part, grey] = reach('srgb', outside)
  const [red, green, blue] = drawnIn(outside, part, grey)
  const [r, g, b] = through(cube, [encode(red), encode(green), encode(blue)])
  const result = apply(TO_WORKING.srgb, [decodeShown(r), decodeShown(g), decodeShown(b)])
  const brightness = luminance(result)
  const far = Math.max(part, LEAST_REACH)
  const back = (channel: number) => brightness + (channel - brightness) / far
  return notNegative([back(result[0]), back(result[1]), back(result[2])])
}

const decodeShown = (encoded: number) => decode(Math.min(Math.max(encoded, 0), 1))
