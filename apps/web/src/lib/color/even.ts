import type { Adjustments } from '@/lib/api/schema.gen'

import { drawThrough, type Even, type Lut, put, shape } from './lut'
import { clamp, decode, encode, SRGB_LUMINANCE } from './space'

/*
 * Light by place: dark areas of a photo are brightened and bright ones darkened, by a small map of what the photo has
 * where. Why and how is told in the crate `elea-color` (`even.rs`), which this follows and whose `even-cases.json` it is
 * tested against.
 */

/** The longer side of the map. */
const SIDE = 256
const AREA = 14
const DETAIL = 0.35
/** 18 % grey in stops, from where all others count. */
export const MIDDLE = -2.47
/** Added to all light, so that noise in black does not count. */
export const BLACK = 0.002
export const LIFT = 1.9
export const HOLD = 0.7
export const DEEP = 4.2
export const FADE = 4.5
export const HIGH = 2.2
export const RELIEF = 0.2
/** Steps of the table over the root of light. */
const ROOTS = 4096

export interface LightMap {
  width: number
  height: number
  /**
   * Three numbers a cell: the light of the area is the light of the pixel times the first plus the second. The third is
   * how much of what is dark there is without any difference.
   */
  cells: Float32Array<ArrayBuffer>
}

type Pixels = Pick<ImageData, 'data' | 'width' | 'height'>

/** What a table needs beside it for these settings. */
export const evenOf = ({ evenLight = 0, exposure = 0 }: Adjustments): Even | undefined =>
  evenLight === 0 ? undefined : { amount: evenLight / 100, exposure }

function smooth(value: number): number {
  const x = clamp(value)
  return x * x * (3 - 2 * x)
}

const stops = (light: number) => Math.log2(light + BLACK) - MIDDLE

const LEVELS = Float64Array.from({ length: 256 }, (_, level) => decode(level / 255))

/** What each level of red, green and blue adds to the light of a pixel. */
const [RED, GREEN, BLUE] = SRGB_LUMINANCE.map((part) => LEVELS.map((light) => light * part))

const lightAt = (data: Uint8ClampedArray, index: number) =>
  RED[data[index]] + GREEN[data[index + 1]] + BLUE[data[index + 2]]

/** For each of `of` pixels the two of `cells` it lies in, and which part of each it covers. */
const covered = (of: number, cells: number) =>
  Array.from({ length: of }, (_, pixel) => {
    const first = Math.floor((pixel * cells) / of)
    const last = Math.floor(((pixel + 1) * cells - 1) / of)
    const second = last > first ? ((pixel + 1) * cells - last * of) / of : 0
    return { first, last, second, rest: cells / of - second }
  })

export function lightMap({ data, width: across, height: down }: Pixels): LightMap {
  const long = Math.max(across, down)
  const cells = (side: number) => Math.max(1, Math.floor((side * Math.min(SIDE, long)) / long))
  const [width, height] = [cells(across), cells(down)]
  const columns = covered(across, width)
  const sums = new Float64Array(width * height)
  const line = new Float64Array(width)
  let index = 0
  for (const { first, last, second, rest } of covered(down, height)) {
    line.fill(0)
    for (const column of columns) {
      const light = lightAt(data, index)
      line[column.first] += light * column.rest
      line[column.last] += light * column.second
      index += 4
    }
    for (const [column, light] of line.entries()) {
      sums[first * width + column] += light * rest
      sums[last * width + column] += light * second
    }
  }
  return mapOf(sums.map(stops), width, height)
}

/** The mean of the square around each value, less of it at the borders. */
function blurred(values: Float64Array, width: number, radius: number): Float64Array {
  const across = (from: Float64Array, length: number) => {
    const lines = from.length / length
    // Turned by a quarter, so doing it twice blurs both ways.
    const result = new Float64Array(from.length)
    const sums = new Float64Array(length + 1)
    for (let line = 0; line < lines; line += 1) {
      for (let at = 0; at < length; at += 1) sums[at + 1] = sums[at] + from[line * length + at]
      for (let at = 0; at < length; at += 1) {
        const [start, end] = [Math.max(at - radius, 0), Math.min(at + radius + 1, length)]
        result[at * lines + line] = (sums[end] - sums[start]) / (end - start)
      }
    }
    return result
  }
  return across(across(values, width), values.length / width)
}

/** Of the light of its cells, in stops from middle grey. */
function mapOf(lights: Float64Array, width: number, height: number): LightMap {
  const radius = Math.max(Math.floor(Math.max(width, height) / AREA), 2)
  const half = Math.floor(radius / 2)
  const blur = (values: Float64Array, by = radius) => blurred(values, width, by)
  const soft = (values: Float64Array) => blur(blur(values, half), half)
  const squares = lights.map((light) => light * light)
  const means = blur(lights)
  const spread = (centres: Float64Array, by: number) =>
    blur(squares, by).map((square, cell) => Math.max(square - centres[cell] ** 2, 0))
  const far = spread(means, radius)
  const near = spread(blur(lights, 2), 2)
  const usual = near.reduce((sum, value) => sum + value, 0) / near.length + 0.02
  const sharp = far.map((value, cell) => {
    const edge = Math.min(Math.max((near[cell] + 0.02) / usual, 0.3), 8)
    return value / (value + DETAIL / edge)
  })
  const slopes = soft(sharp)
  const offsets = soft(means.map((mean, cell) => mean * (1 - sharp[cell])))

  const dark = lights.map((light, cell) => smooth(-slopes[cell] * light - offsets[cell] - 1.5))
  const weighted = (values: Float64Array) => blur(values.map((value, cell) => value * dark[cell]))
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

/** For each of `of` pixels the two of `cells` its middle lies between and how far it is towards the second. */
const between = (of: number, cells: number) =>
  Array.from({ length: of }, (_, pixel) => {
    const place = Math.min(Math.max(((pixel + 0.5) / of) * cells - 0.5, 0), cells - 1)
    const first = Math.floor(place)
    return { first, second: Math.min(first + 1, cells - 1), part: place - first }
  })

/** How many stops a pixel gets that is `off` from an area of the light `area`, of which `open` has something to show. */
function change(area: number, off: number, open: number): number {
  const lift = LIFT * smooth(-area / DEEP) * (1 - smooth((-area - DEEP) / FADE))
  return (lift + RELIEF * Math.min(Math.max(off, -1.5), 1.5)) * open - HOLD * smooth(area / HIGH)
}

function evenOut(lut: Lut, { amount, exposure }: Even, map: LightMap, { data, width, height }: Pixels): void {
  const last = lut.size - 1
  // One more than there are roots, to mix the last one with.
  const places = Float32Array.from(
    { length: ROOTS + 2 },
    (_, root) => shape(lut, encode(Math.min(root / ROOTS, 1) ** 2)) * last,
  )
  const placeOf = (light: number) => {
    const root = Math.sqrt(Math.min(light, 1)) * ROOTS
    const low = Math.floor(root)
    return places[low] + (places[low + 1] - places[low]) * (root - low)
  }
  const brighter = 2 ** exposure
  const { cells } = map
  const columns = between(width, map.width)
  const line = new Float64Array(3 * map.width)
  let index = 0
  for (const { first, second, part } of between(height, map.height)) {
    const [above, below] = [3 * first * map.width, 3 * second * map.width]
    for (let at = 0; at < line.length; at += 1) {
      line[at] = cells[above + at] + (cells[below + at] - cells[above + at]) * part
    }
    for (const { first: left, second: right, part: across } of columns) {
      const slope = line[3 * left] + (line[3 * right] - line[3 * left]) * across
      const offset = line[3 * left + 1] + (line[3 * right + 1] - line[3 * left + 1]) * across
      const flat = line[3 * left + 2] + (line[3 * right + 2] - line[3 * left + 2]) * across
      const own = stops(lightAt(data, index))
      const area = slope * own + offset
      const gain = 2 ** (amount * change(area + exposure, own - area, 1 - flat))
      const red = LEVELS[data[index]]
      const green = LEVELS[data[index + 1]]
      const blue = LEVELS[data[index + 2]]
      // White stays white, whatever the gain.
      const most = Math.min(Math.max(red, green, blue) * brighter, 1)
      const factor = gain / (1 + most * (gain - 1))
      put(lut, data, index, placeOf(red * factor), placeOf(green * factor), placeOf(blue * factor))
      index += 4
    }
  }
}

/** Gives a picture its light and colour as the server does. `map` is of the photo it is a copy of, in any size. */
export function drawPicture(lut: Lut, picture: Pixels, map?: LightMap): void {
  if (lut.even) evenOut(lut, lut.even, map ?? lightMap(picture), picture)
  else drawThrough(lut, picture.data)
}
