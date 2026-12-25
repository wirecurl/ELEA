import type { Adjustments } from '@/lib/api/schema.gen'

import { CLEARED, COARSE, type DetailMap, detailMap, fitting } from './detail'
import { change, type LightMap, lightMap } from './even'
import { between, type Cells, LEVELS, lightAt, mixRow, type Pixels, stops } from './grid'
import { drawThrough, type Local, type Lut, put, shape } from './lut'
import { dot, encode, SRGB_LUMINANCE } from './space'

/*
 * What a pixel becomes by what is around it, all of it before the table. Why and how is told in the crate `elea-color`
 * (`local.rs`), which this follows.
 */

/** Steps of the table over the root of light. */
const ROOTS = 4096
export const CLARITY = 1
export const CLEAR = 1.4
export const TEXTURE = 1.6
export const SMOOTHED = 0.85
/** How much of what clarity and texture add stays away from skin. */
export const SPARED = 0.5
export const DENSE = 0.85
export const EDGE = 0.15
export const TINTED = 0.6
export const REPAID = 0.6
export const HAZED = 0.3

/** What a table needs beside it for these settings. */
export function localOf(settings: Adjustments): Local | undefined {
  const { evenLight = 0, texture = 0, clarity = 0, dehaze = 0, exposure = 0 } = settings
  if ([evenLight, texture, clarity, dehaze].every((amount) => amount === 0)) return undefined
  return { even: evenLight / 100, texture: texture / 100, clarity: clarity / 100, dehaze: dehaze / 100, exposure }
}

export const needsLight = ({ local }: Lut): boolean => local !== undefined && local.even > 0

export const needsDetail = ({ local }: Lut): boolean =>
  local !== undefined && [local.texture, local.clarity, local.dehaze].some((amount) => amount !== 0)

export interface Maps {
  light?: LightMap
  detail?: DetailMap
}

/** Reads a map pixel by pixel, row by row, mixing the cells a pixel lies between. */
function reader(cells: ArrayLike<number>, size: Cells, channels: number, { width, height }: Cells) {
  const [columns, rows] = [between(width, size.width), between(height, size.height)]
  const line = new Float64Array(channels * size.width)
  let first = 0
  let second = 0
  let part = 0
  return {
    row: (row: number) => mixRow(line, cells, rows[row]),
    column: (column: number) => {
      const place = columns[column]
      first = channels * place.first
      second = channels * place.second
      part = place.part
    },
    at: (channel: number) => line[first + channel] + (line[second + channel] - line[first + channel]) * part,
  }
}

/** Changes `light` by what is around the pixel, whose own light is `own` stops, and tells how many more it gets. */
type Step = (light: Float64Array, own: number) => number
interface Layer {
  row: (row: number) => void
  step: (column: number) => Step
}

function evenly({ even, exposure }: Local, map: LightMap, size: Cells): Layer {
  const cell = reader(map.cells, map, 3, size)
  const step: Step = (_, own) => {
    const area = cell.at(0) * own + cell.at(1)
    return even * change(area + exposure, own - area, 1 - cell.at(2))
  }
  return {
    row: cell.row,
    step: (column) => {
      cell.column(column)
      return step
    },
  }
}

function detailed({ texture, clarity, dehaze }: Local, map: DetailMap, size: Cells): Layer {
  const small = fitting(map.fine, size)
  const cell = reader(map.cells, map, 4, size)
  const fine = reader(small.cells, small, 2, size)
  const { air, lost } = map
  const whole = dot(SRGB_LUMINANCE, air)
  const coarse = texture * (texture > 0 ? TEXTURE : SMOOTHED) * COARSE
  const repaid = REPAID * lost * Math.max(dehaze, 0)
  /** A channel without so much `more` haze than light. What is as bright as the haze itself stays as it is. */
  const clear = (channel: number, haze: number, more: number) => {
    const below = Math.max(haze - channel, 0)
    const veil = (more * below * below) / (below + EDGE * haze)
    return channel - (veil * channel) / Math.sqrt(Math.sqrt(channel ** 4 + (veil / DENSE) ** 4 + 1e-12))
  }
  const step: Step = (light, own) => {
    const area = cell.at(0) * own + cell.at(1)
    const off = own - area
    const skin = SPARED * (fine.at(1) / 255)
    const stronger = (clarity * CLARITY * off) / Math.sqrt(1 + (off / CLEAR) ** 2)
    const finer = coarse * ((fine.at(0) - 128) / 127)
    if (dehaze > 0) {
      const part = CLEARED * dehaze * Math.min(Math.max(cell.at(2) * area + cell.at(3), 0), 1)
      const more = part / (1 - part)
      const grey = light[0] * SRGB_LUMINANCE[0] + light[1] * SRGB_LUMINANCE[1] + light[2] * SRGB_LUMINANCE[2]
      const scale = clear(grey, whole, more) / (grey + 1e-6)
      for (let index = 0; index < 3; index += 1) {
        const plain = light[index] * scale
        light[index] = plain + (clear(light[index], air[index], more) - plain) * TINTED
      }
    } else if (dehaze < 0) {
      for (let index = 0; index < 3; index += 1) light[index] += (air[index] - light[index]) * HAZED * -dehaze
    }
    return stronger * (clarity > 0 ? 1 - skin : 1) + finer * (texture > 0 ? 1 - skin : 1) + repaid
  }
  return {
    row: (row) => {
      cell.row(row)
      fine.row(row)
    },
    step: (column) => {
      cell.column(column)
      fine.column(column)
      return step
    },
  }
}

/**
 * Gives a picture its light and colour as the server does, but for a vignette. `maps` are of the photo it is a copy of, in
 * any size; those that are missing are made of the picture itself.
 */
export function drawPicture(lut: Lut, picture: Pixels, maps: Maps = {}): void {
  const { local } = lut
  const { data, width, height } = picture
  if (!local) {
    drawThrough(lut, data)
    return
  }
  const layers = [
    ...(needsDetail(lut) ? [detailed(local, maps.detail ?? detailMap(picture), picture)] : []),
    ...(needsLight(lut) ? [evenly(local, maps.light ?? lightMap(picture), picture)] : []),
  ]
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
  const brighter = 2 ** local.exposure
  const light = new Float64Array(3)
  let index = 0
  for (let row = 0; row < height; row += 1) {
    for (const layer of layers) layer.row(row)
    for (let column = 0; column < width; column += 1) {
      const own = stops(lightAt(data, index))
      light[0] = LEVELS[data[index]]
      light[1] = LEVELS[data[index + 1]]
      light[2] = LEVELS[data[index + 2]]
      let more = 0
      for (const layer of layers) more += layer.step(column)(light, own)
      const gain = 2 ** more
      // White stays white, whatever the gain.
      const most = Math.min(Math.max(light[0], light[1], light[2]) * brighter, 1)
      const factor = gain / (1 + most * (gain - 1))
      put(lut, data, index, placeOf(light[0] * factor), placeOf(light[1] * factor), placeOf(light[2] * factor))
      index += 4
    }
  }
}
