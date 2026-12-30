import type {
  Adjustments,
  ColorRange,
  CurvePoint,
  EditStyle,
  Grain,
  Look,
  Sharpness,
  Tone,
  Vignette,
} from '@/lib/api/schema.gen'
import { DEFAULT_BLENDING, RANGES, type RangeName, TONES, type ToneName } from '@/lib/color/color'
import { CURVE_END } from '@/lib/color/curve'
import type { Amounts } from '@/lib/detail/module'

import { all, between, type Check, fields, text } from './checks'

/*
 * Light and colour settings as they are stored: what is neutral is left out. What the numbers mean is defined in the
 * protocol crate (`adjustments.rs`).
 */

/**
 * The sliders that are a number of their own: exposure in stops, even light and what is taken out of noise from 0 to 100,
 * the others from -100.
 */
export const LIGHT = ['exposure', 'contrast', 'highlights', 'shadows', 'whites', 'blacks', 'evenLight'] as const
export const COLOUR = ['temperature', 'tint', 'vibrance', 'saturation'] as const
export const DETAIL = ['texture', 'clarity', 'dehaze'] as const
export const NOISE = ['noise', 'colorNoise'] as const
export const AMOUNTS = [...LIGHT, ...COLOUR, ...DETAIL, ...NOISE] as const
export type Amount = (typeof AMOUNTS)[number]
export const SHARPNESS_PARTS = ['amount', 'radius', 'protection'] as const
export type SharpnessPart = (typeof SHARPNESS_PARTS)[number]
/** What each part of the sharpness is when it is left out. */
export const SHARPNESS: Required<Sharpness> = { amount: 0, radius: 1, protection: 30 }
/** The ends of its radius, in pixels of the file. */
export const RADII = [0.5, 3] as const
export const VIGNETTE_PARTS = ['amount', 'midpoint', 'feather', 'roundness'] as const
export type VignettePart = (typeof VIGNETTE_PARTS)[number]
/** What each part of a vignette is when it is left out. */
export const VIGNETTE: Required<Vignette> = { amount: 0, midpoint: 50, feather: 50, roundness: 0 }
export const GRAIN_PARTS = ['amount', 'size', 'roughness'] as const
export type GrainPart = (typeof GRAIN_PARTS)[number]
/** What each part of grain is when it is left out. */
export const GRAIN: Required<Grain> = { amount: 0, size: 25, roughness: 50 }
export const MAX_EXPOSURE = 5
/** The `process` of an exposure that changes light as if the camera had caught more or less of it. */
export const PROCESS = 2
export const MAX_AMOUNT = 100

export const CURVES = ['master', 'red', 'green', 'blue'] as const
export type CurveName = (typeof CURVES)[number]
export const MAX_CURVE_POINTS = 32

/** The curve that does nothing. A curve is level outside its points, so between two others the diagonal does. */
export const STRAIGHT: readonly CurvePoint[] = [
  { x: 0, y: 0 },
  { x: CURVE_END, y: CURVE_END },
]

/** More points on the straight line do nothing either, but somebody put them there to drag them next. */
const isStraight = (points: readonly CurvePoint[]) =>
  points.length === STRAIGHT.length &&
  points.every(({ x, y }, index) => x === STRAIGHT[index].x && y === STRAIGHT[index].y)

/** An object without its fields that are missing, or nothing when none is left. */
export function withoutGaps<T extends object>(fields: T): T | undefined {
  const entries = Object.entries(fields).filter(([, value]) => value !== undefined)
  return entries.length > 0 ? (Object.fromEntries(entries) as T) : undefined
}

export const orNothing = (value: number | undefined, neutral = 0) => (value === neutral ? undefined : value)

const tidyRange = ({ hue, saturation, luminance }: ColorRange) =>
  withoutGaps({ hue: orNothing(hue), saturation: orNothing(saturation), luminance: orNothing(luminance) })

/** The hue of a tone without a colour is kept: the slider beside it still stands there. */
const tidyTone = ({ hue, saturation, luminance }: Tone) => tidyRange({ hue, saturation, luminance })

const tidySharpness = (sharpness: Sharpness) =>
  withoutGaps<Sharpness>(
    Object.fromEntries(SHARPNESS_PARTS.map((part) => [part, orNothing(sharpness[part], SHARPNESS[part])])),
  )

const tidyVignette = (vignette: Vignette) =>
  withoutGaps<Vignette>(
    Object.fromEntries(VIGNETTE_PARTS.map((part) => [part, orNothing(vignette[part], VIGNETTE[part])])),
  )

const tidyGrain = (grain: Grain) =>
  withoutGaps<Grain>(Object.fromEntries(GRAIN_PARTS.map((part) => [part, orNothing(grain[part], GRAIN[part])])))

/** The settings without anything that is neutral, their fields always in the same order. */
export function tidy(settings: Adjustments): Adjustments {
  const { sharpness, vignette, grain, curves, ranges, grading, look } = settings
  const curve = (name: CurveName) => {
    const points = curves?.[name]
    return points && points.length > 0 && !isStraight(points) ? points : undefined
  }
  const range = (name: RangeName) => ranges?.[name] && tidyRange(ranges[name])
  const tone = (name: ToneName) => grading?.[name] && tidyTone(grading[name])
  return (
    withoutGaps<Adjustments>({
      ...Object.fromEntries(AMOUNTS.map((name) => [name, orNothing(settings[name])])),
      process: settings.process,
      sharpness: sharpness && tidySharpness(sharpness),
      vignette: vignette && tidyVignette(vignette),
      grain: grain && tidyGrain(grain),
      curves: withoutGaps(Object.fromEntries(CURVES.map((name) => [name, curve(name)]))),
      ranges: withoutGaps(Object.fromEntries(RANGES.map((name) => [name, range(name)]))),
      grading: withoutGaps({
        ...Object.fromEntries(TONES.map((name) => [name, tone(name)])),
        balance: orNothing(grading?.balance),
        blending: orNothing(grading?.blending, DEFAULT_BLENDING),
      }),
      look,
    }) ?? {}
  )
}

/** Whether settings change nothing. They may still say how the exposure of masks changes light. */
export const isNeutral = (settings: Adjustments | undefined): boolean =>
  settings === undefined || Object.keys(tidy({ ...settings, process: undefined })).length === 0

export const sameAdjustments = (a: Adjustments = {}, b: Adjustments = {}): boolean =>
  JSON.stringify(tidy(a)) === JSON.stringify(tidy(b))

/** The same at `strength` percent: every amount is that part of itself. */
export function atStrength(settings: Adjustments, strength: number): Adjustments {
  if (strength === 0) return {}
  const part = strength / 100
  const times = (value: number | undefined) => value && value * part
  const { sharpness, vignette, grain, curves, ranges, grading, look } = settings
  const scaledRange = ({ hue, saturation, luminance }: ColorRange): ColorRange => ({
    hue: times(hue),
    saturation: times(saturation),
    luminance: times(luminance),
  })
  const scaledTone = (tone: Tone): Tone => ({ ...scaledRange(tone), hue: tone.hue })
  const scaledCurve = (points: readonly CurvePoint[]) => points.map(({ x, y }) => ({ x, y: x + (y - x) * part }))
  return tidy({
    ...Object.fromEntries(AMOUNTS.map((name) => [name, times(settings[name])])),
    process: settings.process,
    sharpness: sharpness && { ...sharpness, amount: times(sharpness.amount) },
    vignette: vignette && { ...vignette, amount: times(vignette.amount) },
    grain: grain && { ...grain, amount: times(grain.amount) },
    curves: curves && mapped(CURVES, curves, scaledCurve),
    ranges: ranges && mapped(RANGES, ranges, scaledRange),
    grading: grading && {
      ...mapped(TONES, grading, scaledTone),
      balance: grading.balance,
      blending: grading.blending,
    },
    look: look && { ...look, strength: look.strength * part },
  })
}

/** What `change` makes of the fields that are there. */
function mapped<Name extends string, T>(
  names: readonly Name[],
  fields: Partial<Record<Name, T>>,
  change: (value: T) => T,
): Partial<Record<Name, T>> {
  const result: Partial<Record<Name, T>> = {}
  for (const name of names) {
    const value = fields[name]
    if (value !== undefined) result[name] = change(value)
  }
  return result
}

/** What settings take out of noise and how sharp they make a photo; `undefined` when that is nothing. */
export function detailOf({ sharpness, noise = 0, colorNoise = 0 }: Adjustments): Amounts | undefined {
  const { amount, ...shape } = { ...SHARPNESS, ...sharpness }
  return amount || noise || colorNoise ? { sharpness: amount, ...shape, noise, colorNoise } : undefined
}

/** Only what is done to a photo after its noise was taken away and it was sharpened. */
export const withoutDetail = (settings: Adjustments = {}): Adjustments => ({
  ...settings,
  sharpness: undefined,
  noise: undefined,
  colorNoise: undefined,
})

/** Whether settings are nothing but a look. */
export const isOnlyLook = ({ look, ...rest }: Adjustments): boolean => look !== undefined && isNeutral(rest)

/**
 * Settings as a style for a photo that has `current`. They replace its light and colour, except that exposure, even
 * light, white balance, dehazing, sharpness and noise reduction, which are right for that one photo, stay where the style
 * has none of its own. A style that is nothing but a look replaces only the look.
 */
export function styled(settings: Adjustments, current: Adjustments): Adjustments {
  if (isOnlyLook(settings)) return tidy({ ...current, look: settings.look })
  const { exposure, process } = settings.exposure ? settings : current
  const evenLight = settings.evenLight || current.evenLight
  const dehaze = settings.dehaze || current.dehaze
  const { temperature, tint } = settings.temperature || settings.tint ? settings : current
  const sharpness = settings.sharpness?.amount ? settings.sharpness : current.sharpness
  const noise = settings.noise || current.noise
  const colorNoise = settings.colorNoise || current.colorNoise
  return tidy({ ...settings, exposure, process, evenLight, temperature, tint, dehaze, sharpness, noise, colorNoise })
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)

/**
 * The settings `strength` percent of the way from `own` to `fitted`, which are these with a style. What is the same in
 * both stays at every strength. A curve, a tone of the grading or a look that takes the place of another does so at
 * once and only then grows, since there is nothing between the two; so does the way an exposure changes light.
 */
export function towards(own: Adjustments, fitted: Adjustments, strength: number): Adjustments {
  const [from, to] = [tidy(own), tidy(fitted)]
  if (strength === 0) return from
  const part = strength / 100
  const mix = (a = 0, b = 0) => a + (b - a) * part
  const grown = atStrength(to, strength)
  const range = (a: ColorRange = {}, b: ColorRange = {}): ColorRange => ({
    hue: mix(a.hue, b.hue),
    saturation: mix(a.saturation, b.saturation),
    luminance: mix(a.luminance, b.luminance),
  })
  /** One that goes keeps its shape on the way. */
  const shaped = <T extends { amount?: number }>(a: T | undefined, b: T | undefined) => {
    const amount = mix(a?.amount, b?.amount)
    return { ...(!b?.amount && amount !== 0 ? a : b), amount }
  }
  const sameLook = from.look && to.look && from.look.name === to.look.name && from.look.lut === to.look.lut
  return tidy({
    ...Object.fromEntries(AMOUNTS.map((name) => [name, mix(from[name], to[name])])),
    process: (from.exposure && !to.exposure ? from : to).process,
    sharpness: shaped(from.sharpness, to.sharpness),
    vignette: shaped(from.vignette, to.vignette),
    grain: shaped(from.grain, to.grain),
    curves: Object.fromEntries(
      CURVES.map((name) => [name, (same(from.curves?.[name], to.curves?.[name]) ? to : grown).curves?.[name]]),
    ),
    ranges: Object.fromEntries(RANGES.map((name) => [name, range(from.ranges?.[name], to.ranges?.[name])])),
    grading: {
      ...Object.fromEntries(
        TONES.map((name) => [name, (same(from.grading?.[name], to.grading?.[name]) ? to : grown).grading?.[name]]),
      ),
      balance: to.grading?.balance,
      blending: to.grading?.blending,
    },
    look: sameLook && to.look ? { ...to.look, strength: mix(from.look?.strength, to.look.strength) } : grown.look,
  })
}

/** `settings` with everything that differs between `earlier` and `later` as it is in the latter. */
export function withChanges(settings: Adjustments, earlier: Adjustments, later: Adjustments): Adjustments {
  const [before, after] = [tidy(earlier), tidy(later)]
  const pick = <T>(held: T, old: T, next: T): T => (same(old, next) ? held : next)
  const range = (name: RangeName): ColorRange => {
    const [held, old, next] = [settings, before, after].map(({ ranges }) => ranges?.[name] ?? {})
    return {
      hue: pick(held.hue, old.hue, next.hue),
      saturation: pick(held.saturation, old.saturation, next.saturation),
      luminance: pick(held.luminance, old.luminance, next.luminance),
    }
  }
  const [held, old, next] = [settings, before, after].map(({ grading }) => grading ?? {})
  const hasExposed = before.exposure !== after.exposure || before.process !== after.process
  return tidy({
    ...Object.fromEntries(AMOUNTS.map((name) => [name, pick(settings[name], before[name], after[name])])),
    process: (hasExposed ? after : settings).process,
    sharpness: Object.fromEntries(
      SHARPNESS_PARTS.map((part) => [
        part,
        pick(settings.sharpness?.[part], before.sharpness?.[part], after.sharpness?.[part]),
      ]),
    ),
    vignette: Object.fromEntries(
      VIGNETTE_PARTS.map((part) => [
        part,
        pick(settings.vignette?.[part], before.vignette?.[part], after.vignette?.[part]),
      ]),
    ),
    grain: Object.fromEntries(
      GRAIN_PARTS.map((part) => [part, pick(settings.grain?.[part], before.grain?.[part], after.grain?.[part])]),
    ),
    curves: Object.fromEntries(
      CURVES.map((name) => [name, pick(settings.curves?.[name], before.curves?.[name], after.curves?.[name])]),
    ),
    ranges: Object.fromEntries(RANGES.map((name) => [name, range(name)])),
    grading: Object.fromEntries(
      [...TONES, 'balance' as const, 'blending' as const].map((name) => [
        name,
        pick(held[name], old[name], next[name]),
      ]),
    ),
    look: pick(settings.look, before.look, after.look),
  })
}

const amount = between(-MAX_AMOUNT, MAX_AMOUNT)
const onCurve = between(0, CURVE_END)
const point = fields({ x: onCurve, y: onCurve }, ['x', 'y'])
const isPoint = (value: unknown): value is CurvePoint => point(value)
const curvePoints: Check = (value) =>
  Array.isArray(value) &&
  value.length >= 2 &&
  value.length <= MAX_CURVE_POINTS &&
  value.every(isPoint) &&
  value.every(({ x }, index) => index === 0 || x - value[index - 1].x >= 1)
const settingsFields = fields({
  ...all(AMOUNTS, amount),
  exposure: between(-MAX_EXPOSURE, MAX_EXPOSURE),
  process: (value) => value === PROCESS,
  evenLight: between(0, MAX_AMOUNT),
  ...all(NOISE, between(0, MAX_AMOUNT)),
  sharpness: fields({ ...all(SHARPNESS_PARTS, between(0, MAX_AMOUNT)), radius: between(...RADII) }),
  vignette: fields({
    ...all(['amount', 'roundness'], amount),
    ...all(['midpoint', 'feather'], between(0, MAX_AMOUNT)),
  }),
  grain: fields(all(GRAIN_PARTS, between(0, MAX_AMOUNT))),
  curves: fields(all(CURVES, curvePoints)),
  ranges: fields(all(RANGES, fields(all(['hue', 'saturation', 'luminance'], amount)))),
  grading: fields({
    ...all(TONES, fields({ hue: between(0, 360), saturation: between(0, MAX_AMOUNT), luminance: amount })),
    balance: amount,
    blending: between(0, MAX_AMOUNT),
  }),
  look: fields({ name: text, lut: text, strength: between(0, MAX_AMOUNT) }, ['name', 'strength']),
})

/** Whether a value from outside are settings as {@link tidy} leaves them. */
export const isAdjustments = (value: unknown): value is Adjustments => settingsFields(value)

const styleFields = fields(
  {
    ...all(['adjustments', 'own', 'fitted'], settingsFields),
    name: text,
    exact: (value) => typeof value === 'boolean',
    strength: between(0, 100),
  },
  ['strength'],
)

/** Whether a value from outside is a style whose settings are such. */
export const isEditStyle = (value: unknown): value is EditStyle => styleFields(value)

/** The settings with another look, or none. */
export const withLook = (settings: Adjustments, look: Look | undefined): Adjustments => tidy({ ...settings, look })

export const withAmount = (settings: Adjustments, name: Amount, value: number): Adjustments =>
  tidy({ ...settings, [name]: value })

export const withSharpness = (settings: Adjustments, change: Sharpness): Adjustments =>
  tidy({ ...settings, sharpness: { ...settings.sharpness, ...change } })

export const withVignette = (settings: Adjustments, change: Vignette): Adjustments =>
  tidy({ ...settings, vignette: { ...settings.vignette, ...change } })

export const withGrain = (settings: Adjustments, change: Grain): Adjustments =>
  tidy({ ...settings, grain: { ...settings.grain, ...change } })

export const withCurve = (settings: Adjustments, name: CurveName, points: CurvePoint[]): Adjustments =>
  tidy({ ...settings, curves: { ...settings.curves, [name]: points } })

export const withRange = (settings: Adjustments, name: RangeName, change: ColorRange): Adjustments =>
  tidy({ ...settings, ranges: { ...settings.ranges, [name]: { ...settings.ranges?.[name], ...change } } })

export const withTone = (settings: Adjustments, name: ToneName, change: Tone): Adjustments =>
  tidy({ ...settings, grading: { ...settings.grading, [name]: { ...settings.grading?.[name], ...change } } })

export const withGrading = (
  settings: Adjustments,
  change: Pick<NonNullable<Adjustments['grading']>, 'balance' | 'blending'>,
): Adjustments => tidy({ ...settings, grading: { ...settings.grading, ...change } })
