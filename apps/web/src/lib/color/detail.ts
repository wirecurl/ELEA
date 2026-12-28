import { tint } from './color'
import {
  between,
  blurred,
  type Cells,
  cellsOf,
  guided,
  LEVELS,
  lightOf,
  means,
  mixRow,
  type Pixels,
  smooth,
  stops,
  type Values,
} from './grid'
import { dot, LUMINANCE, type Rgb, type Space } from './space'

/*
 * What a photo has where, for texture, clarity and dehazing. Why and how is told in the crate `elea-color` (`detail.rs`),
 * which this follows and whose `detail-cases.json` it is tested against.
 */

const SIDE = 512
export const FINE_SIDE = 2048
const CLARITY_AREA = 40
const HAZE_AREA = 40
const HAZE_REACH = 16
const SKIN_AREAS = [16, 32]
const TEXTURE_AREA = 400
const CLARITY_DETAIL = 0.6
const HAZE_DETAIL = 0.03
const TEXTURE_DETAIL = 0.15
/** The strongest texture, in stops. */
export const COARSE = 0.5
const DAY = 0.35
const DARK = 0.35
/** How much of the haze goes at most. */
export const CLEARED = 0.8

export interface DetailMap extends Cells {
  /**
   * Four numbers a cell: the light of the area is that of the pixel times the first plus the second, and its haze is
   * that light times the third plus the fourth.
   */
  cells: Values
  fine: Fine
  /** The light in the haze. */
  air: Rgb
  /** How many stops the photo gets darker without its haze. */
  lost: number
}

/** The finer map: two bytes a cell, 255 steps of texture around 128, and how much of an area is skin. */
export interface Fine extends Cells {
  cells: Uint8Array<ArrayBuffer>
}

export function detailMap(picture: Pixels): DetailMap {
  const { data, colorSpace: space = 'srgb' } = picture
  const lightAt = lightOf(picture)
  const [size, fine] = [cellsOf(picture, SIDE), cellsOf(picture, FINE_SIDE)]
  const colors = means(picture, size, 3, (pixel, channel) => LEVELS[data[4 * pixel + channel]])
  const lights = means(picture, fine, 1, (pixel) => lightAt(4 * pixel)).map(stops)
  const { width, height } = size
  const long = Math.max(width, height)

  const colorAt = (cell: number): Rgb => [colors[3 * cell], colors[3 * cell + 1], colors[3 * cell + 2]]
  const areas = new Float32Array(width * height).map((_, cell) => dot(LUMINANCE[space], colorAt(cell)))
  const levels = areas.map(stops)
  const tints = Array.from(areas, (_, cell) => tint(space, colorAt(cell)))
  const light = guided(levels, levels, width, Math.max(Math.floor(long / CLARITY_AREA), 1), CLARITY_DETAIL)
  const { parts, air, lost } = hazeOf(colorAt, space, areas, tints, size)
  const haze = guided(levels, parts, width, Math.max(Math.floor(long / HAZE_REACH), 1), HAZE_DETAIL)
  const cells = new Float32Array(4 * areas.length)
  for (const [cell, slope] of light.slopes.entries()) {
    cells.set([slope, light.offsets[cell], haze.slopes[cell], haze.offsets[cell]], 4 * cell)
  }
  return { width, height, cells, fine: fineOf(lights, fine, skinOf(tints, size), size), air, lost }
}

type Tint = ReturnType<typeof tint>

/** How much each cell looks like skin of whatever tone: by its colour, and without one by what is around it. */
function skinOf(tints: readonly Tint[], { width, height }: Cells): Values {
  let [sum, weight] = [0, 1e-3]
  for (const [a, b] of tints) {
    const grey = 1 - smooth((Math.hypot(a, b) - 0.03) / 0.03)
    sum += grey * b
    weight += grey
  }
  const cool = Math.min(Math.max(sum / weight, -0.04), 0)
  const cells = Float32Array.from(
    tints,
    ([a, b]) =>
      smooth((a + 0.03) / 0.022) *
      (1 - smooth((a - 0.17) / 0.05)) *
      smooth((b - cool + 0.012) / 0.018) *
      (1 - smooth((b - 0.16) / 0.04)),
  )
  const colored = Float32Array.from(tints, ([a, b]) => smooth((Math.hypot(a, b) - 0.08) / 0.05))
  const clear = cells.map((part) => smooth((part - 0.75) / 0.2))
  const told = colored.map((part, cell) => Math.max(part, clear[cell]))
  for (const area of SKIN_AREAS) {
    const radius = Math.max(Math.floor(Math.max(width, height) / area), 1)
    const around = (values: Values) => blurred(blurred(values, width, radius), width, radius)
    const [skin, all] = [around(clear), around(told)]
    for (const [cell, part] of cells.entries()) {
      const share = skin[cell] / Math.max(all[cell], 0.4)
      cells[cell] = Math.max(part, smooth((share - 0.4) / 0.3) * (1 - colored[cell]))
    }
  }
  return blurred(cells, width, 2)
}

/** The haze of a photo: how much of the light in each cell it is. */
function hazeOf(
  colorAt: (cell: number) => Rgb,
  space: Space,
  lights: Values,
  tints: readonly Tint[],
  { width, height }: Cells,
) {
  const radius = Math.max(Math.floor(Math.max(width, height) / HAZE_AREA), 1)
  const veils = opened(lights, width, radius).map((light, cell) => {
    const [a, b] = tints[cell]
    return light * (1 - smooth((Math.hypot(a, b) - 0.05) / 0.13))
  })
  const bright = Math.max(veils.toSorted()[Math.floor(((veils.length - 1) * 98) / 100)], DAY)
  const parts = veils.map((veil) => {
    const part = Math.min(veil / bright, 1)
    return part * smooth(part / DARK)
  })

  const sums = [1e-3, 1e-3, 1e-3]
  let lost = 0
  for (const [cell, light] of lights.entries()) {
    const weight = smooth((parts[cell] - 0.7) / 0.3)
    for (const [channel, value] of colorAt(cell).entries()) sums[channel] += weight * value
    const part = CLEARED * parts[cell]
    const clear = light - (Math.max(bright - light, 0) * part) / (1 - part)
    lost += (stops(light) - stops(Math.max(clear, 0.1 * light))) / lights.length
  }
  const [red, green, blue] = sums
  const whole = dot(LUMINANCE[space], [red, green, blue])
  // Half of its colour, as what is grey in it would else become the opposite.
  const half = (channel: number) => (bright * (1 + channel / whole)) / 2
  const air: Rgb = [half(red), half(green), half(blue)]
  return { parts, air, lost: Math.min(Math.max(lost, 0), 2) }
}

/** The values without what is brighter than its surroundings and smaller than `radius` both ways, edges where they were. */
function opened(values: Values, width: number, radius: number): Values {
  const across = (from: Values, length: number, least: boolean) => {
    const lines = from.length / length
    // Turned by a quarter each time.
    const result = new Float32Array(from.length)
    for (let line = 0; line < lines; line += 1) {
      for (let at = 0; at < length; at += 1) {
        const start = line * length
        const end = start + Math.min(at + radius + 1, length)
        let found = from[start + at]
        for (let index = start + Math.max(at - radius, 0); index < end; index += 1) {
          if (least ? from[index] < found : from[index] > found) found = from[index]
        }
        result[at * lines + line] = found
      }
    }
    return result
  }
  const height = values.length / width
  const pass = (from: Values, least: boolean) => across(across(from, width, least), height, least)
  return pass(pass(values, true), false)
}

/** Of the light of its cells in stops, with `skin` from a map of another size. */
function fineOf(lights: Values, size: Cells, skin: Values, skinSize: Cells): Fine {
  const { width, height } = size
  const long = Math.max(width, height)
  // Finer than that is for sharpening, and not to be seen in a smaller copy.
  const even = blurred(lights, width, Math.ceil(long / FINE_SIDE))
  const { slopes, offsets } = guided(even, even, width, Math.max(Math.floor(long / TEXTURE_AREA), 1), TEXTURE_DETAIL)
  const columns = between(width, skinSize.width)
  const line = new Float64Array(skinSize.width)
  const cells = new Uint8Array(2 * lights.length)
  let cell = 0
  for (const row of between(height, skinSize.height)) {
    mixRow(line, skin, row)
    for (const { first, second, part } of columns) {
      const off = even[cell] - slopes[cell] * even[cell] - offsets[cell]
      const texture = off / Math.sqrt(1 + (off / COARSE) ** 2) / COARSE
      cells[2 * cell] = 128.5 + 127 * texture
      cells[2 * cell + 1] = 255 * (line[first] + (line[second] - line[first]) * part) + 0.5
      cell += 1
    }
  }
  return { width, height, cells }
}

/** For a copy of the photo in another size, which has no use for finer cells than its own. */
export function fitting(fine: Fine, { width, height }: Cells): Fine {
  if (width >= fine.width && height >= fine.height) return fine
  const size = { width: Math.min(width, fine.width), height: Math.min(height, fine.height) }
  const cells = means(fine, size, 2, (cell, channel) => fine.cells[2 * cell + channel])
  return { ...size, cells: Uint8Array.from(cells, (value) => value + 0.5) }
}
