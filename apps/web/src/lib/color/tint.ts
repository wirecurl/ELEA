import type { TintRange } from '@/lib/api/schema.gen'

import { MASK_SIDE } from './brightness'
import { fromOklab, oklab } from './color'
import { blurred, type Cells, cellsOf, LEVELS, means, type Pixels, smooth, type Values } from './grid'
import { apply, drawnIn, encode, inverse, reach, type Rgb, TO_WORKING } from './space'

/*
 * What colour a photo has at each place, for the colour ranges of masks. Why and how is told in the crate `elea-color`
 * (`tint.rs`), which this follows and whose `mask-cases.json` it is tested against.
 */

/** The longer side of the map. */
const SIDE = 512
const EDGES = 170
const FLAT = 0.001
/** Below this lightness a tint counts less and less. */
export const DARK = 0.15
/** How far from the colour of a range it is whole, at no tolerance and what all of it adds. */
const NEAR = 0.01
const TOLERATED = 0.07
/** How much further paler and stronger colours of the same hue may be away, and from which tint on all of that counts. */
const STRETCHED = 2
const VIVID = 0.12
/** The lightness in which the colour of a range is shown. */
const SHOWN = 0.7
/** How many numbers a cell has. */
export const TINT_CHANNELS = 8

export interface TintMap extends Cells {
  /** What the roots of the light of a pixel are multiplied with for how red it is and what is added, then for how yellow. */
  cells: Values
}

/** The colour of some light, over its lightness: how red and how yellow. */
export function tintOf(working: Rgb): readonly [red: number, yellow: number] {
  const [lightness, red, yellow] = oklab(working)
  const whole = Math.max(lightness, DARK)
  return [red / whole, yellow / whole]
}

export function tintMap(picture: Pixels): TintMap {
  const { data, colorSpace: space = 'srgb' } = picture
  const shown = cellsOf(picture, MASK_SIDE)
  const fine = means(picture, shown, 3, (pixel, channel) => LEVELS[data[4 * pixel + channel]])
  const size = cellsOf(shown, SIDE)
  const light = means(shown, size, 3, (cell, channel) => fine[3 * cell + channel])
  const count = size.width * size.height
  const targets = [new Float32Array(count), new Float32Array(count)]
  for (let cell = 0; cell < count; cell += 1) {
    const working = apply(TO_WORKING[space], [light[3 * cell], light[3 * cell + 1], light[3 * cell + 2]])
    const [red, yellow] = tintOf(working)
    targets[0][cell] = red
    targets[1][cell] = yellow
  }
  const guides = [0, 1, 2].map((channel) =>
    Float32Array.from({ length: count }, (_, cell) => Math.sqrt(light[3 * cell + channel])),
  )
  const radius = Math.max(Math.floor(Math.max(size.width, size.height) / EDGES), 1)
  return { ...size, cells: guided(guides, targets, size.width, radius) }
}

/** As `guided` of the grid, by three guides for two targets. */
function guided(guides: readonly Values[], targets: readonly Values[], width: number, radius: number): Values {
  const count = guides[0].length
  const blur = (values: Values) => blurred(values, width, radius)
  const product = (one: Values, other: Values) => blur(one.map((value, cell) => value * other[cell]))
  const [r, g, b] = guides.map(blur)
  const [reds, yellows] = targets.map(blur)
  const [rr, rg, rb] = guides.map((guide) => product(guides[0], guide))
  const [gg, gb] = [product(guides[1], guides[1]), product(guides[1], guides[2])]
  const bb = product(guides[2], guides[2])
  const parts = Array.from({ length: TINT_CHANNELS }, () => new Float32Array(count))
  for (const [part, mean] of [reds, yellows].entries()) {
    const [tr, tg, tb] = guides.map((guide) => product(guide, targets[part]))
    const [forRed, forGreen, forBlue, more] = parts.slice(4 * part, 4 * part + 4)
    for (let cell = 0; cell < count; cell += 1) {
      const [mr, mg, mb, middle] = [r[cell], g[cell], b[cell], mean[cell]]
      const vrr = rr[cell] - mr * mr + FLAT
      const vrg = rg[cell] - mr * mg
      const vrb = rb[cell] - mr * mb
      const vgg = gg[cell] - mg * mg + FLAT
      const vgb = gb[cell] - mg * mb
      const vbb = bb[cell] - mb * mb + FLAT
      // The inverse of a symmetric matrix, whose diagonal is never 0.
      const irr = vgg * vbb - vgb * vgb
      const irg = vrb * vgb - vrg * vbb
      const irb = vrg * vgb - vrb * vgg
      const igg = vrr * vbb - vrb * vrb
      const igb = vrg * vrb - vrr * vgb
      const ibb = vrr * vgg - vrg * vrg
      const least = vrr * irr + vrg * irg + vrb * irb
      const [ar, ag, ab] = [tr[cell] - mr * middle, tg[cell] - mg * middle, tb[cell] - mb * middle]
      const sr = (irr * ar + irg * ag + irb * ab) / least
      const sg = (irg * ar + igg * ag + igb * ab) / least
      const sb = (irb * ar + igb * ag + ibb * ab) / least
      forRed[cell] = sr
      forGreen[cell] = sg
      forBlue[cell] = sb
      more[cell] = middle - sr * mr - sg * mg - sb * mb
    }
  }
  const cells = new Float32Array(TINT_CHANNELS * count)
  for (const [channel, values] of parts.map(blur).entries()) {
    for (let cell = 0; cell < count; cell += 1) cells[TINT_CHANNELS * cell + channel] = values[cell]
  }
  return cells
}

type Row = readonly [red: number, yellow: number, more: number]
/**
 * What takes the tint of a place to where the colours of a range are within 1 of the middle, and fade up to 2: along and
 * across the strength of its colour.
 */
export type TintRows = readonly [Row, Row]

export function rowsOf({ red, yellow, tolerance }: TintRange): TintRows {
  const strength = Math.hypot(red, yellow) / 100
  const [cos, sin] = strength > 0 ? [red / 100 / strength, yellow / 100 / strength] : [1, 0]
  const near = NEAR + (TOLERATED * tolerance) / 100
  const along = near * (1 + (STRETCHED - 1) * Math.min(strength / VIVID, 1) ** 2)
  return [
    [cos / along, sin / along, -strength / along],
    [-sin / near, cos / near, 0],
  ]
}

/** How much the range of these rows, `inverted` or not, leaves of a mask where the photo has this tint, 0 to 1. */
export function leavesTint([one, other]: TintRows, inverted: boolean, red: number, yellow: number): number {
  const along = one[0] * red + one[1] * yellow + one[2]
  const across = other[0] * red + other[1] * yellow + other[2]
  const beyond = smooth(Math.sqrt(along * along + across * across) - 1)
  return inverted ? beyond : 1 - beyond
}

/** What to show for the colour of a range, in sRGB from 0 to 255: as vivid as it is, and as bright as any. */
export function swatchOf({ red, yellow }: Pick<TintRange, 'red' | 'yellow'>): Rgb {
  const working = fromOklab([SHOWN, (red / 100) * SHOWN, (yellow / 100) * SHOWN])
  const light = apply(inverse(TO_WORKING.srgb), working)
  const [r, g, b] = drawnIn(light, ...reach('srgb', light))
  return [Math.round(255 * encode(r)), Math.round(255 * encode(g)), Math.round(255 * encode(b))]
}
