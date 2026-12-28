import { blurred, type Cells, cellsOf, lightOf, means, type Pixels, smooth, stops, type Values } from './grid'

/*
 * Light by place: dark areas of a photo are brightened and bright ones darkened, by a small map of what the photo has
 * where. Why and how is told in the crate `elea-color` (`even.rs`), which this follows and whose `even-cases.json` it is
 * tested against.
 */

/** The longer side of the map. */
const SIDE = 256
const AREA = 14
const DETAIL = 0.35
export const LIFT = 1.9
export const HOLD = 0.7
export const DEEP = 4.2
export const FADE = 4.5
export const HIGH = 2.2
export const RELIEF = 0.2

export interface LightMap extends Cells {
  /**
   * Three numbers a cell: the light of the area is the light of the pixel times the first plus the second. The third is
   * how much of what is dark there is without any difference.
   */
  cells: Values
}

/** Of the light of its cells, in stops from middle grey. */
export function lightMap(picture: Pixels): LightMap {
  const { width, height } = cellsOf(picture, SIDE)
  const lightAt = lightOf(picture)
  const lights = means(picture, { width, height }, 1, (pixel) => lightAt(4 * pixel)).map(stops)
  const radius = Math.max(Math.floor(Math.max(width, height) / AREA), 2)
  const half = Math.floor(radius / 2)
  const blur = (values: Values, by = radius) => blurred(values, width, by)
  const soft = (values: Values) => blur(blur(values, half), half)
  const squares = lights.map((light) => light * light)
  const middles = blur(lights)
  const spread = (centres: Values, by: number) =>
    blur(squares, by).map((square, cell) => Math.max(square - centres[cell] ** 2, 0))
  const far = spread(middles, radius)
  const near = spread(blur(lights, 2), 2)
  const usual = near.reduce((sum, value) => sum + value, 0) / near.length + 0.02
  const sharp = far.map((value, cell) => {
    const edge = Math.min(Math.max((near[cell] + 0.02) / usual, 0.3), 8)
    return value / (value + DETAIL / edge)
  })
  const slopes = soft(sharp)
  const offsets = soft(middles.map((mean, cell) => mean * (1 - sharp[cell])))

  const dark = lights.map((light, cell) => smooth(-slopes[cell] * light - offsets[cell] - 1.5))
  const weighted = (values: Values) => blur(values.map((value, cell) => value * dark[cell]))
  const [weights, darkSums, darkSquares] = [blur(dark), weighted(lights), weighted(squares)]
  const flat = soft(
    dark.map((part, cell) => {
      const weight = weights[cell] + 1e-4
      const apart = Math.sqrt(Math.max(darkSquares[cell] / weight - (darkSums[cell] / weight) ** 2, 0))
      return part * (1 - smooth((apart - 0.2) / 0.35))
    }),
  )
  // Among the dark alone again, so that an outline is dark up to its edge.
  const share = soft(dark)
  const cells = new Float32Array(3 * lights.length)
  for (const [cell, slope] of slopes.entries()) {
    cells.set([slope, offsets[cell], flat[cell] / (share[cell] + 1e-3)], 3 * cell)
  }
  return { width, height, cells }
}

/** How many stops a pixel gets that is `off` from an area of the light `area`, of which `open` has something to show. */
export function change(area: number, off: number, open: number): number {
  const lift = LIFT * smooth(-area / DEEP) * (1 - smooth((-area - DEEP) / FADE))
  return (lift + RELIEF * Math.min(Math.max(off, -1.5), 1.5)) * open - HOLD * smooth(area / HIGH)
}
