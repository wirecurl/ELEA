import type { Adjustments, ColorRange, Tone } from '@/lib/api/schema.gen'

import { apply, clamp, decode, inverse, type Matrix, type Rgb, type Space, TO_WORKING } from './space'

const WORKING_TO_LMS: Matrix = [
  [0.7154484634929428, 0.3527915479817276, -0.06824001147467045],
  [0.27441165511793514, 0.6677976408748948, 0.05779070400717001],
  [0.10978443849083738, 0.18619828746596992, 0.7040172740431927],
]
/** From the cube roots of light on the cones. */
const LMS_TO_LAB: Matrix = [
  [0.2104542567, 0.7936177902, -0.0040720469],
  [1.9779984951, -2.428592205, 0.4505937099],
  [0.0259040371, 0.7827717662, -0.8086758033],
]
const FROM_LAB = inverse(LMS_TO_LAB)
const FROM_LMS = inverse(WORKING_TO_LMS)

/** The colour ranges by their hues in Oklab. */
export const RANGES = ['red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'] as const
export type RangeName = (typeof RANGES)[number]
const HUES = [29.23, 52.78, 109.77, 142.5, 194.77, 264.05, 293.77, 328.36]

export const TONES = ['shadows', 'midtones', 'highlights', 'global'] as const
export type ToneName = (typeof TONES)[number]
export const DEFAULT_BLENDING = 50

/** The part of the way to the next hue a range moves at most. */
const HUE_SHIFT = 0.5
const RANGE_LUMINANCE = 0.25
/** Below this chroma a colour is more and more a grey, whose brightness no range changes. */
const GREY = 0.06
/** Below this chroma a colour is grey to the eye, and its hue is one of chance. */
const COLOURLESS = 0.008
/** The part of a colour from which on a range counts for it beside the one that has the most of it. */
const SHARED = 0.15
/** Above this chroma vibrance no longer adds any. */
const VIVID = 0.25
/** The hue of skin, and how far from it vibrance is still held back. */
const SKIN = 55
const SKIN_WIDTH = 35
const GRADING_CHROMA = 0.13
const GRADING_LUMINANCE = 0.25

/** Rises smoothly from 0 at 0 to 1 at 1. */
function smooth(value: number): number {
  const x = clamp(value)
  return x * x * (3 - 2 * x)
}

const mod = (value: number, by: number) => ((value % by) + by) % by

/** Lightness and the two axes of colour, 0 and 0 for grey. */
export function oklab(working: Rgb): Rgb {
  const [l, m, s] = apply(WORKING_TO_LMS, working)
  return apply(LMS_TO_LAB, [Math.cbrt(l), Math.cbrt(m), Math.cbrt(s)])
}

export function fromOklab(lab: Rgb): Rgb {
  const [l, m, s] = apply(FROM_LAB, lab)
  return apply(FROM_LMS, [l * l * l, m * m * m, s * s * s])
}

/** How far a colour is from grey towards red and towards yellow over its lightness, in linear light of a space. */
export function tint(space: Space, color: Rgb): readonly [red: number, yellow: number] {
  const [lightness, a, b] = oklab(apply(TO_WORKING[space], color))
  const whole = Math.max(lightness, 0.02)
  return [a / whole, b / whole]
}

/** Colour ranges, vibrance, saturation and grading, or `undefined` when they change nothing. */
export function color(adjustments: Adjustments): ((working: Rgb) => Rgb) | undefined {
  const { ranges, grading } = adjustments
  const shiftRanges = ranges && RANGES.some((name) => isRangeSet(ranges[name])) ? rangeShift(ranges) : undefined
  const grade = grading && TONES.some((name) => isToneSet(grading[name])) ? grader(grading) : undefined
  const vibrance = (adjustments.vibrance ?? 0) / 100
  const saturation = (adjustments.saturation ?? 0) / 100
  if (!shiftRanges && !grade && vibrance === 0 && saturation === 0) return undefined
  return (working) => {
    let [lightness, a, b] = oklab(working)
    let chroma = Math.hypot(a, b)
    let hue = mod((Math.atan2(b, a) * 180) / Math.PI, 360)
    if (shiftRanges) [lightness, chroma, hue] = shiftRanges(lightness, chroma, hue)
    chroma *= vibranceAt(vibrance, chroma, hue) * (1 + saturation)
    const angle = (hue * Math.PI) / 180
    a = chroma * Math.cos(angle)
    b = chroma * Math.sin(angle)
    if (grade) [lightness, a, b] = grade(lightness, a, b)
    return fromOklab([lightness, a, b])
  }
}

const isRangeSet = (range: ColorRange | undefined) =>
  Boolean(range && (range.hue || range.saturation || range.luminance))
const isToneSet = (tone: Tone | undefined) => Boolean(tone && (tone.saturation || tone.luminance))

/** What vibrance multiplies a chroma by: pale colours gain and lose more than vivid ones, and skin gains less. */
function vibranceAt(vibrance: number, chroma: number, hue: number): number {
  const vivid = Math.min(chroma / VIVID, 1)
  if (vibrance < 0) return 1 + vibrance * (0.9 - 0.5 * vivid)
  const fromSkin = Math.abs(mod(hue - SKIN + 180, 360) - 180)
  const skin = 1 - smooth(fromSkin / SKIN_WIDTH)
  return 1 + vibrance * (1 - vivid) ** 2 * (1 - 0.5 * skin)
}

function rangeShift(ranges: NonNullable<Adjustments['ranges']>) {
  const set = RANGES.map((name, index) => {
    const { hue = 0, saturation = 0, luminance = 0 } = ranges[name] ?? {}
    return { hue: hue * room(index, hue), saturation, luminance }
  })
  return (lightness: number, chroma: number, hue: number): Rgb => {
    const { first, second, part } = neighbours(hue)
    const [one, two] = [set[first], set[second]]
    const mix = (a: number, b: number) => (a + (b - a) * part) / 100
    const lighter = mix(one.luminance, two.luminance) * smooth(chroma / GREY) * RANGE_LUMINANCE
    return [
      lightness + lighter * 4 * lightness * Math.max(1 - lightness, 0),
      chroma * (1 + mix(one.saturation, two.saturation)),
      hue + mix(one.hue, two.hue) * HUE_SHIFT,
    ]
  }
}

/** The ranges that change a colour. */
export interface Aim {
  /** The one that changes it the most. */
  range: RangeName
  /** Another one that has a say in it, and how far that goes along with the first: 0 to 1. */
  beside?: { range: RangeName; share: number }
}

/** The ranges at a colour as it comes to them; `undefined` for a grey. */
export function rangesAt(working: Rgb): Aim | undefined {
  const [, a, b] = oklab(working)
  if (Math.hypot(a, b) < COLOURLESS) return undefined
  const { first, second, part } = neighbours(mod((Math.atan2(b, a) * 180) / Math.PI, 360))
  const [range, other, less] = part > 0.5 ? [second, first, 1 - part] : [first, second, part]
  return {
    range: RANGES[range],
    ...(less >= SHARED && { beside: { range: RANGES[other], share: less / (1 - less) } }),
  }
}

/** The two ranges a hue lies between and how much of it belongs to the second. */
function neighbours(hue: number) {
  const second = Math.max(
    HUES.findIndex((start) => hue < start),
    0,
  )
  const first = (second + HUES.length - 1) % HUES.length
  const between = mod(hue - HUES[first], 360) / mod(HUES[second] - HUES[first], 360)
  return { first, second, part: (1 - Math.cos(between * Math.PI)) / 2 }
}

/** How many degrees there are from a range to the next one, on the side it is moved to. */
function room(range: number, towards: number): number {
  const other = (range + (towards > 0 ? 1 : HUES.length - 1)) % HUES.length
  const distance = mod(HUES[other] - HUES[range], 360)
  return Math.min(distance, 360 - distance)
}

function grader(grading: NonNullable<Adjustments['grading']>) {
  const tones = TONES.map((name) => {
    const { hue = 0, saturation = 0, luminance = 0 } = grading[name] ?? {}
    const angle = wheelHue(hue)
    const chroma = (saturation / 100) * GRADING_CHROMA
    return {
      a: Math.cos(angle) * chroma,
      b: Math.sin(angle) * chroma,
      lightness: (luminance / 100) * GRADING_LUMINANCE,
    }
  })
  // The lightness in the middle between dark and light, and how far around it they mix.
  const middle = 0.55 - (0.25 * (grading.balance ?? 0)) / 100
  const width = 0.15 + (0.3 * (grading.blending ?? DEFAULT_BLENDING)) / 100
  const [dark, mid, light, all] = tones
  return (lightness: number, a: number, b: number): Rgb => {
    const rise = (centre: number) => smooth((lightness - centre + width) / (2 * width))
    const [bright, notDark] = [rise(middle + 0.15), rise(middle - 0.15)]
    const sum = (axis: 'a' | 'b' | 'lightness') =>
      dark[axis] * (1 - notDark) + mid[axis] * (notDark - bright) + light[axis] * bright + all[axis]
    // Black and white stay without colour.
    const ends = smooth(Math.min(lightness, 1 - lightness) / 0.2)
    const shifted = sum('lightness')
    const space = shifted > 0 ? 1 - lightness : lightness
    return [lightness + shifted * Math.max(space, 0), a + sum('a') * ends, b + sum('b') * ends]
  }
}

/** The pure sRGB colour at `degrees` of the colour wheel, encoded. */
export function wheelColor(degrees: number): Rgb {
  const sixth = mod(degrees, 360) / 60
  const channel = (shift: number) => clamp(Math.abs(mod(sixth + shift, 6) - 3) - 1)
  return [channel(0), channel(4), channel(2)]
}

function wheelHue(degrees: number): number {
  const [red, green, blue] = wheelColor(degrees)
  const [, a, b] = oklab(apply(TO_WORKING.srgb, [decode(red), decode(green), decode(blue)]))
  return Math.atan2(b, a)
}
