import type { Mask, MaskSubject, PhotoEdit } from '@/lib/api/schema.gen'

import recipes from '../../../../crates/editing/improvements.json'
import { slider } from './base'
import type { SkyTones } from './color/sky'
import type { SubjectTones } from './color/surroundings'
import type { Full } from './mask-names'
import {
  MASK_AMOUNTS,
  MAX_MASKS,
  MAX_SHAPES,
  MAX_SUBJECTS,
  sameMasks,
  sameSubject,
  shapesOf,
  subjectsOf,
  tidyMask,
} from './masks'

/*
 * Improvements of the sky, or of the persons or the subject of a photo, at a touch. An edit does not say that it has
 * one: it is told by its masks, which have exactly the values of a recipe at some strength. Why and how is told in the
 * crate `elea-editing` (`improvements.rs`), which this follows and whose `improvement-cases.json` it is tested against.
 */

const DRIFT = 0.006
const COLOUR = 0.004

/**
 * What can be made of what in a photo, in the order in which it is offered. The subject is all persons, one of them or
 * what else the photo is of.
 */
export const IMPROVEMENTS = {
  sky: ['bluer', 'dramatic', 'evening'],
  subject: ['brighter', 'standOut', 'greyAround'],
} as const
export type Improved = keyof typeof IMPROVEMENTS
export type Improvement = (typeof IMPROVEMENTS)[Improved][number]

const improvedBy = ({ kind }: MaskSubject): Improved => (kind === 'sky' ? 'sky' : 'subject')

/** Why one does not suit a photo. */
export type Unsuited =
  'white' | 'dark' | 'glowing' | 'noBlue' | 'noClouds' | 'onlyBlue' | 'greenish' | 'alone' | 'colourless'

/** How strong each begins, or why it does not suit the photo. */
export type Starts = readonly { improvement: Improvement; start: number | Unsuited }[]

/** An improvement and how strong it is, 1 to 100. */
export interface Laying {
  improvement: Improvement
  strength: number
}

/** What is in the way of one. */
export type NoRoom = Full | 'subjects'

/** One on a photo, what it is of, and which of the masks are its own. */
export interface Laid extends Laying {
  subject: MaskSubject
  masks: readonly number[]
}

type Base = PhotoEdit['raw']

const RECIPES: Record<Improvement, readonly Mask[]> = recipes

/** Half a step goes away from zero, as on the server. */
const rounded = (value: number) => (Math.sign(value) * Math.round(Math.abs(value) * 100)) / 100
const weakened = (value: number, strength: number) => (Math.sign(value) * Math.round(Math.abs(value * strength))) / 100

/** How strong each begins on this sky, or why it does not suit it. */
export function startsOnSky({ lightness, clouds, chroma, red, yellow, blue, warm, lost }: SkyTones): Starts {
  const isPale = chroma < 0.06
  const none = (): Unsuited | undefined => {
    if (lost > 0.4 || (lightness > 0.93 && isPale)) return 'white'
    if (lightness < 0.35 && isPale && warm < 0.3) return 'dark'
    return warm > 0.3 && chroma > 0.12 ? 'glowing' : undefined
  }
  const evening = () => {
    if (blue > 0.9) return 'onlyBlue'
    if (red < yellow && chroma > 0.035 && warm < 0.05) return 'greenish'
    return warm > 0.3 ? 40 : 60
  }
  const hasClouds = clouds >= (blue > 0.8 ? 0.045 : 0.03)
  return [
    { improvement: 'bluer', start: none() ?? (blue < 0.25 ? 'noBlue' : inSteps(120 - 700 * chroma, 40, 90)) },
    { improvement: 'dramatic', start: none() ?? (hasClouds ? inSteps(150 * lightness - 45, 35, 90) : 'noClouds') },
    { improvement: 'evening', start: none() ?? evening() },
  ]
}

/** The same for a subject. Only how much darker it is than what is around it counts, never how dark it is. */
export function startsOnSubject({ lightness, around }: SubjectTones): Starts {
  const darker = around ? Math.min(around.lightness, 0.85) - lightness : 0
  return [
    { improvement: 'brighter', start: inSteps(25 + 100 * darker, 35, 70) },
    { improvement: 'standOut', start: around ? 60 : 'alone' },
    { improvement: 'greyAround', start: !around ? 'alone' : around.chroma < COLOUR ? 'colourless' : 100 },
  ]
}

const inSteps = (strength: number, least: number, most: number) =>
  Math.round(Math.min(Math.max(strength, least), most) / 5) * 5

/** Its masks, for an edit that starts from `raw`. */
function masksOf({ improvement, strength }: Laying, subject: MaskSubject, raw: Base): Mask[] {
  return RECIPES[improvement].map(({ adjustments = {}, ...mask }) => {
    const amounts = Object.fromEntries(MASK_AMOUNTS.map((name) => [name, weakened(adjustments[name] ?? 0, strength)]))
    return tidyMask({
      ...mask,
      subject,
      adjustments: { ...amounts, temperature: rounded(slider(raw, amounts.temperature)) },
    })
  })
}

/**
 * That of `improved` among the `masks` of an edit that starts from `raw`. Of several that somebody made by hand it is
 * one.
 */
export function improvementIn(masks: readonly Mask[], improved: Improved, raw: Base): Laid | undefined {
  const known = masks.map(told)
  // Most strengths are ruled out by these two alone.
  const mayBe = ({ improvement, strength }: Laying) =>
    RECIPES[improvement].every(({ adjustments: whole }) =>
      masks.some(({ adjustments }) =>
        (['exposure', 'saturation'] as const).every(
          (name) => (adjustments?.[name] ?? 0) === weakened(whole?.[name] ?? 0, strength),
        ),
      ),
    )
  for (const subject of subjectsOf(masks).filter((one) => improvedBy(one) === improved)) {
    for (const improvement of IMPROVEMENTS[improved]) {
      for (let strength = 100; strength >= 1; strength -= 1) {
        if (!mayBe({ improvement, strength })) continue
        const wanted = masksOf({ improvement, strength }, subject, raw).map(told)
        const places = wanted.map(({ rest, temperature }) =>
          known.findIndex((mask) => mask.rest === rest && Math.abs(mask.temperature - temperature) <= DRIFT),
        )
        if (!places.includes(-1)) return { improvement, strength, subject, masks: places }
      }
    }
  }
  return undefined
}

/** A mask in a form that can be compared, its temperature apart. */
function told(mask: Mask): { rest: string; temperature: number } {
  const { temperature, ...others } = mask.adjustments ?? {}
  return { rest: JSON.stringify(tidyMask({ ...mask, adjustments: others })), temperature: temperature ?? 0 }
}

/**
 * The `masks` of an edit with another improvement in the place of the one they have of the same, or with none: that of
 * all persons gives way to one of a single person, and that of the sky stays beside both. Masks that were made by hand
 * stay. Says what is in the way when there is no room for it.
 */
export function withImprovement(
  masks: readonly Mask[],
  next: Laying | undefined,
  subject: MaskSubject,
  raw: Base,
): Mask[] | NoRoom {
  const before = improvementIn(masks, improvedBy(subject), raw)?.masks ?? []
  const others = masks.filter((_, index) => !before.includes(index))
  const place = before.length > 0 ? Math.min(...before) : others.length
  const made = others.toSpliced(place, 0, ...(next ? masksOf(next, subject, raw) : []))
  if (made.length > MAX_MASKS) return 'masks'
  if (shapesOf(made).length > MAX_SHAPES) return 'shapes'
  return subjectsOf(made).length > MAX_SUBJECTS ? 'subjects' : made
}

type Masked = Pick<PhotoEdit, 'masks' | 'raw'>

const allIn = ({ masks = [], raw }: Masked) =>
  (['sky', 'subject'] as const).map((improved) => improvementIn(masks, improved, raw))

/** Whether one is as it was, though its masks may have other numbers for another light. */
const isSame = (one: Laid | undefined, other: Laid | undefined) =>
  one?.improvement === other?.improvement &&
  one?.strength === other?.strength &&
  (!one || !other || sameSubject(one.subject, other.subject))

/** One that is other than before; without a strength it is gone. */
export interface ImprovementChange {
  improvement: Improvement
  of: NonNullable<MaskSubject['kind']>
  strength?: number
}

/**
 * What changed about the improvements of a photo, nothing when other masks changed as well, and which of its masks are
 * those of improvements that stayed the same.
 */
export function improvementChanges(before: Masked, after: Masked): { changes: ImprovementChange[]; kept: number[] } {
  const [were, are] = [allIn(before), allIn(after)]
  const othersOf = ({ masks = [] }: Masked, laid: typeof are) =>
    masks.filter((_, index) => !laid.some((one) => one?.masks.includes(index)))
  const kept = are.flatMap((one, index) => (one && isSame(one, were[index]) ? one.masks : []))
  if (!sameMasks(othersOf(before, were), othersOf(after, are))) return { changes: [], kept }
  const changes = are.flatMap((now, index) => {
    const one = now ?? were[index]
    if (!one || isSame(now, were[index])) return []
    return [{ improvement: one.improvement, of: one.subject.kind ?? 'subject', ...(now && { strength: now.strength }) }]
  })
  return { changes, kept }
}
