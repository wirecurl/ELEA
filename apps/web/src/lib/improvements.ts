import type { Mask, MaskSubject, PhotoEdit } from '@/lib/api/schema.gen'

import recipes from '../../../../crates/editing/improvements.json'
import { slider } from './base'
import type { SkyTones } from './color/sky'
import type { Full } from './mask-names'
import { MASK_AMOUNTS, MAX_MASKS, MAX_SHAPES, MAX_SUBJECTS, shapesOf, subjectsOf, tidyMask } from './masks'

/*
 * Improvements of the sky at a touch. An edit does not say that it has one: it is told by its masks, which have exactly
 * the values of a recipe at some strength. Why and how is told in the crate `elea-editing` (`improvements.rs`), which
 * this follows and whose `improvement-cases.json` it is tested against.
 */

const DRIFT = 0.006

/** What can be made of a sky, in the order in which it is offered. */
export const IMPROVEMENTS = ['bluer', 'dramatic', 'evening'] as const
export type Improvement = (typeof IMPROVEMENTS)[number]

/** Why one does not suit a sky. */
export type Unsuited = 'white' | 'dark' | 'glowing' | 'noBlue' | 'noClouds' | 'onlyBlue' | 'greenish'

/** An improvement and how strong it is, 1 to 100. */
export interface Laying {
  improvement: Improvement
  strength: number
}

/** What is in the way of one. */
export type NoRoom = Full | 'subjects'

/** One on a photo, and which of the masks are its own. */
export interface Laid extends Laying {
  masks: readonly number[]
}

type Base = PhotoEdit['raw']

const RECIPES: Record<Improvement, readonly Mask[]> = recipes

/** Half a step goes away from zero, as on the server. */
const rounded = (value: number) => (Math.sign(value) * Math.round(Math.abs(value) * 100)) / 100
const weakened = (value: number, strength: number) => (Math.sign(value) * Math.round(Math.abs(value * strength))) / 100

/** How strong it begins on this sky, or why it does not suit it. */
export function startOn(improvement: Improvement, sky: SkyTones): number | Unsuited {
  const { lightness, clouds, chroma, red, yellow, blue, warm, lost } = sky
  const isPale = chroma < 0.06
  if (lost > 0.4 || (lightness > 0.93 && isPale)) return 'white'
  if (lightness < 0.35 && isPale && warm < 0.3) return 'dark'
  if (warm > 0.3 && chroma > 0.12) return 'glowing'
  switch (improvement) {
    case 'bluer':
      return blue < 0.25 ? 'noBlue' : inSteps(120 - 700 * chroma, 40, 90)
    case 'dramatic':
      return clouds < (blue > 0.8 ? 0.045 : 0.03) ? 'noClouds' : inSteps(150 * lightness - 45, 35, 90)
    case 'evening':
      if (blue > 0.9) return 'onlyBlue'
      if (red < yellow && chroma > 0.035 && warm < 0.05) return 'greenish'
      return warm > 0.3 ? 40 : 60
  }
}

const inSteps = (strength: number, least: number, most: number) =>
  Math.round(Math.min(Math.max(strength, least), most) / 5) * 5

/** Its masks, for an edit that starts from `raw`. */
function masksOf({ improvement, strength }: Laying, sky: MaskSubject, raw: Base): Mask[] {
  return RECIPES[improvement].map(({ adjustments = {}, ...mask }) => {
    const amounts = Object.fromEntries(MASK_AMOUNTS.map((name) => [name, weakened(adjustments[name] ?? 0, strength)]))
    return tidyMask({
      ...mask,
      subject: sky,
      adjustments: { ...amounts, temperature: rounded(slider(raw, amounts.temperature)) },
    })
  })
}

/** The improvement among the `masks` of an edit that starts from `raw`. Of several that somebody made by hand it is one. */
export function improvementIn(masks: readonly Mask[], raw: Base): Laid | undefined {
  const known = masks.map(told)
  // Most strengths are ruled out by this alone.
  const exposures = new Set(masks.map(({ adjustments }) => adjustments?.exposure ?? 0))
  const mayBe = ({ improvement, strength }: Laying) =>
    RECIPES[improvement].every(({ adjustments }) => exposures.has(weakened(adjustments?.exposure ?? 0, strength)))
  for (const sky of subjectsOf(masks).filter(({ kind }) => kind === 'sky')) {
    for (const improvement of IMPROVEMENTS) {
      for (let strength = 100; strength >= 1; strength -= 1) {
        if (!mayBe({ improvement, strength })) continue
        const wanted = masksOf({ improvement, strength }, sky, raw).map(told)
        const places = wanted.map(({ rest, temperature }) =>
          known.findIndex((mask) => mask.rest === rest && Math.abs(mask.temperature - temperature) <= DRIFT),
        )
        if (!places.includes(-1)) return { improvement, strength, masks: places }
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
 * The `masks` of an edit with another improvement of `sky` in the place of the one they have, or with none. All others
 * stay, those of the sky as well. Says what is in the way when there is no room for it.
 */
export function withImprovement(
  masks: readonly Mask[],
  next: Laying | undefined,
  sky: MaskSubject,
  raw: Base,
): Mask[] | NoRoom {
  const before = improvementIn(masks, raw)?.masks ?? []
  const others = masks.filter((_, index) => !before.includes(index))
  const place = before.length > 0 ? Math.min(...before) : others.length
  const made = others.toSpliced(place, 0, ...(next ? masksOf(next, sky, raw) : []))
  if (made.length > MAX_MASKS) return 'masks'
  if (shapesOf(made).length > MAX_SHAPES) return 'shapes'
  return subjectsOf(made).length > MAX_SUBJECTS ? 'subjects' : made
}
