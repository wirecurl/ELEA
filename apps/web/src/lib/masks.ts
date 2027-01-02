import type {
  Adjustments,
  BrightnessRange,
  Mask,
  MaskAdjustments,
  MaskCircle,
  MaskPart,
  MaskSubject,
  SubjectKind,
  TintRange,
} from '@/lib/api/schema.gen'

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
/** The most parts of a mask beside its own shape, and the most shapes of all masks together. */
export const MAX_PARTS = 7
export const MAX_SHAPES = 24
/** The most subjects that all masks of a photo are of together. */
export const MAX_SUBJECTS = 2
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

const tidySubject = ({ map, kind }: MaskSubject): MaskSubject => ({
  map,
  ...(kind !== undefined && kind !== 'subject' && { kind }),
})

/** What a mask and each of its parts has: a gradient, a circle, the subject or none of them, with strokes on it. */
export type MaskShape = Omit<MaskPart, 'subtracts'>

const tidyShape = ({ gradient, circle, subject, strokes, inverted }: MaskShape): MaskShape => ({
  ...(gradient && { gradient: { from: gradient.from, to: gradient.to } }),
  ...(circle && { circle: tidyCircle(circle) }),
  ...(subject && { subject: tidySubject(subject) }),
  ...(strokes?.length && {
    strokes: strokes.map(({ radius, softness, erases, points }) => ({
      radius,
      softness,
      ...(erases && { erases }),
      points,
    })),
  }),
  ...(inverted && { inverted }),
})

const tidyPart = ({ subtracts, ...shape }: MaskPart): MaskPart => ({
  ...(subtracts && { subtracts }),
  ...tidyShape(shape),
})

const tidyRange = ({ low, high, inverted }: BrightnessRange): BrightnessRange => ({
  low,
  high,
  ...(inverted && { inverted }),
})

const tidyTint = ({ red, yellow, tolerance, inverted }: TintRange): TintRange => ({
  red,
  yellow,
  tolerance,
  ...(inverted && { inverted }),
})

/** A mask without anything that is neutral, its fields always in the same order. */
export function tidyMask({ parts, brightness, color, adjustments = {}, ...shape }: Mask): Mask {
  const amounts = tidyAmounts(adjustments)
  return {
    ...tidyShape(shape),
    ...(parts?.length && { parts: parts.map(tidyPart) }),
    ...(brightness && { brightness: tidyRange(brightness) }),
    ...(color && { color: tidyTint(color) }),
    ...(amounts && { adjustments: amounts }),
  }
}

export const sameMasks = (a: readonly Mask[] = [], b: readonly Mask[] = []): boolean =>
  a === b || JSON.stringify(a.map(tidyMask)) === JSON.stringify(b.map(tidyMask))

/**
 * A mask where it was not, within the same ranges: what was added to it is taken away from the rest, and the other way
 * round.
 */
export const invertedMask = (mask: Mask): Mask => ({
  ...mask,
  inverted: !mask.inverted,
  parts: mask.parts?.map((part) => ({ ...part, subtracts: !part.subtracts })),
})

/** The own shapes of masks and those of their parts. */
export const shapesOf = (masks: readonly Mask[]): MaskShape[] => masks.flatMap((mask) => [mask, ...(mask.parts ?? [])])

export const sameSubject = (a: MaskSubject, b: MaskSubject): boolean =>
  a.map === b.map && (a.kind ?? 'subject') === (b.kind ?? 'subject')

/** What a photo has one of at most, so that its kind tells which map is meant. Persons it may have several of. */
export type SingleKind = Exclude<SubjectKind, 'person' | 'everyone'>

/** The subjects that masks are of, each once. */
export function subjectsOf(masks: readonly Mask[]): MaskSubject[] {
  const subjects = shapesOf(masks).flatMap(({ subject }) => subject ?? [])
  return subjects.filter((subject, index) => subjects.findIndex((other) => sameSubject(subject, other)) === index)
}

/** The subject of this kind that masks are of, if any is. */
export const subjectOfKind = (masks: readonly Mask[], wanted: SingleKind): MaskSubject | undefined =>
  subjectsOf(masks).find(({ kind = 'subject' }) => kind === wanted)

/** One shape of a mask: its own is the first, those of its parts follow. */
export const shapeAt = (mask: Mask, index: number): MaskPart | undefined => shapesOf([mask])[index]

/** The mask with another shape in the place of one it has, or after its last. */
export function withShape(mask: Mask, index: number, { subtracts, ...shape }: MaskPart): Mask {
  if (index > 0) return { ...mask, parts: (mask.parts ?? []).toSpliced(index - 1, 1, { subtracts, ...shape }) }
  const { gradient, circle, subject, strokes, inverted } = shape
  return { ...mask, gradient, circle, subject, strokes, inverted }
}

/** What a further shape does to those before it. */
export const JOININGS = ['add', 'subtract', 'within'] as const
export type Joining = (typeof JOININGS)[number]

/** Leaving only what lies within a shape is the same as taking away all around it. */
export const joiningOf = ({ subtracts, inverted }: MaskPart): Joining =>
  !subtracts ? 'add' : inverted ? 'within' : 'subtract'

export const joinedAs = (shape: MaskPart, joining: Joining): MaskPart => ({
  ...shape,
  subtracts: joining !== 'add',
  inverted: joining === 'within',
})

/** Whether what a shape stands for is all around it. */
export const isAround = (shape: MaskPart): boolean => joiningOf(shape) === 'add' && (shape.inverted ?? false)

/** Whether a shape is more than strokes of a brush. */
export const hasShape = ({ gradient, circle, subject }: MaskShape): boolean => Boolean(gradient ?? circle ?? subject)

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
/** The name of a map of a subject. */
const isMap: Check = (value) => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value)
const SUBJECT_KINDS: readonly unknown[] = ['subject', 'sky', 'person', 'everyone'] satisfies SubjectKind[]
const isSubjectKind: Check = (value) => SUBJECT_KINDS.includes(value)
const isSwitch: Check = (value) => typeof value === 'boolean'
const shapeFields: Record<string, Check> = {
  gradient: fields({ from: place, to: place }, ['from', 'to']),
  circle: fields({ centre: place, radii: isPair(between(...CIRCLE_RADII)), angle: between(-180, 180), feather: part }, [
    'centre',
    'radii',
    'feather',
  ]),
  subject: fields({ map: isMap, kind: isSubjectKind }, ['map']),
  strokes: (value) =>
    Array.isArray(value) &&
    value.length <= MAX_STROKES &&
    value.every(
      fields(
        {
          radius: between(...BRUSH_RADII),
          softness: part,
          erases: isSwitch,
          points: (points) => Array.isArray(points) && points.length > 0 && points.every(place),
        },
        ['radius', 'softness', 'points'],
      ),
    ),
  inverted: isSwitch,
}
const partFields = fields({ ...shapeFields, subtracts: isSwitch })
const maskFields = fields({
  ...shapeFields,
  parts: (value) => Array.isArray(value) && value.length <= MAX_PARTS && value.every(partFields),
  brightness: fields({ low: part, high: part, inverted: isSwitch }, ['low', 'high']),
  color: fields({ red: amount, yellow: amount, tolerance: part, inverted: isSwitch }, ['red', 'yellow', 'tolerance']),
  adjustments: fields({
    ...all(MASK_AMOUNTS, amount),
    exposure: between(-MAX_EXPOSURE, MAX_EXPOSURE),
  }),
})

/** Whether this version knows everything about these masks. */
export const areMasks = (masks: readonly Mask[]): boolean =>
  masks.length <= MAX_MASKS &&
  masks.every(maskFields) &&
  shapesOf(masks).length <= MAX_SHAPES &&
  shapesOf(masks).every(
    ({ gradient, circle, subject, strokes }) =>
      [gradient, circle, subject].filter(Boolean).length <= 1 &&
      Boolean(gradient ?? circle ?? subject ?? strokes?.length),
  ) &&
  masks.every((mask) => subjectsOf([mask]).length <= 1) &&
  subjectsOf(masks).length <= MAX_SUBJECTS &&
  shapesOf(masks)
    .flatMap(({ strokes = [] }) => strokes)
    .reduce((count, { points }) => count + points.length, 0) <= MAX_POINTS
