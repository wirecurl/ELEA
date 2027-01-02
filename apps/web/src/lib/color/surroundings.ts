import type { Pixels } from './grid'
import { coloursOf } from './sky'
import type { Rgb } from './space'
import { type Subject, subjectIn } from './subject'

/*
 * How somebody or something in a photo differs from what is around it. What the numbers mean is told in the crate
 * `elea-color` (`surroundings.rs`), which this follows. It is tested against `improvement-cases.json` of the crate
 * `elea-editing`.
 */

const SUBJECT = Math.fround(0.6)
const AROUND = Math.fround(0.4)
const LEAST = 0.02

/** How light the subject of a photo is, and how light and how colourful what is around it, unless it fills the photo. */
export interface SubjectTones {
  lightness: number
  around: { lightness: number; chroma: number } | null
}

/** Reads a small copy of the whole photo in sRGB without its edit. `undefined` when nothing is clearly of the subject. */
export function subjectTones(picture: Pixels, subject: Subject): SubjectTones | undefined {
  const colours = coloursOf(picture)
  const parts = subjectIn(subject, picture)
  const inside = colours.filter((_, index) => parts[index] > SUBJECT)
  const around = colours.filter((_, index) => parts[index] < AROUND)
  if (inside.length === 0) return undefined
  const chroma = around.reduce((sum, [, red, yellow]) => sum + Math.hypot(red, yellow), 0) / around.length
  return {
    lightness: middle(inside),
    around: around.length < LEAST * colours.length ? null : { lightness: middle(around), chroma },
  }
}

/** Half of them are darker. */
function middle(colours: readonly Rgb[]): number {
  const lightness = Float64Array.from(colours, ([value]) => value).sort()
  return lightness[Math.floor(lightness.length / 2)]
}
