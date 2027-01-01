import { MAX_EXPOSURE } from '@/lib/adjustments'
import type { Adjustments } from '@/lib/api/schema.gen'

import { type BrightnessMap, brightnessMap, leaves } from './brightness'
import { PER_PLANE } from './coverage'
import { CLEARED, COARSE, type DetailMap, detailMap, fitting } from './detail'
import { change, type LightMap, lightMap } from './even'
import { between, type Cells, FOLLOWED, LEVELS, lightOf, mixRow, type Pixels, stops, type Whole, wholeOf } from './grid'
import { type Amounts, drawThrough, type Local, type Lut, type MaskLayers, put, shape, type Table } from './lut'
import { dot, encode, LUMINANCE, type Space } from './space'
import { partOf, type SubjectMap } from './subject'
import { leavesTint, rowsOf, TINT_CHANNELS, type TintMap, tintMap } from './tint'

/*
 * What a pixel becomes by where it is: what is around it counts before the table, and masks have tables of their own
 * beside it. Why and how is told in the crate `elea-color` (`local.rs`), which this follows.
 */

/** Added to light before the change that the light of the sensor makes, which its noise counts for as little there. */
export const LEAST = 0.002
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

/** What the settings change by what is around a pixel. */
export const amountsOf = ({
  evenLight = 0,
  texture = 0,
  clarity = 0,
  dehaze = 0,
  exposure = 0,
}: Adjustments): Local => ({
  even: evenLight / 100,
  texture: texture / 100,
  clarity: clarity / 100,
  dehaze: dehaze / 100,
  exposure,
})

const hasDetail = ({ texture, clarity, dehaze }: Amounts) => texture !== 0 || clarity !== 0 || dehaze !== 0

/** What a table needs beside it for these settings. */
export function localOf(settings: Adjustments): Local | undefined {
  const amounts = amountsOf(settings)
  return amounts.even !== 0 || hasDetail(amounts) ? amounts : undefined
}

export const needsLight = ({ local }: Lut): boolean => local !== undefined && local.even > 0

export const needsDetail = ({ local, masks }: Lut): boolean =>
  (local !== undefined && hasDetail(local)) || (masks?.layers.some(({ more }) => hasDetail(more)) ?? false)

export const needsBrightness = ({ masks }: Lut): boolean =>
  masks?.layers.some(({ range }) => range !== undefined) ?? false

export const needsTints = ({ masks }: Lut): boolean => masks?.layers.some(({ color }) => color !== undefined) ?? false

/** The maps of the subjects that masks of a table are of, each once. */
export const subjectsIn = ({ masks }: Lut): string[] => [
  ...new Set(masks?.layers.flatMap(({ subject }) => subject ?? [])),
]

/** Where each of {@link subjectsIn} is. Nothing else may be drawn in the place of one. */
export const subjectsFor = (lut: Lut): SubjectMap[] =>
  subjectsIn(lut).map((map) => {
    const subject = lut.subjects?.get(map)
    if (!subject) throw new Error('the map of a subject is missing')
    return subject
  })

/** Which of {@link subjectsIn} each mask is of, -1 for none. */
export const subjectPlaces = (lut: Lut): number[] => {
  const maps = subjectsIn(lut)
  return lut.masks?.layers.map(({ subject }) => (subject === undefined ? -1 : maps.indexOf(subject))) ?? []
}

export interface Maps {
  light?: LightMap
  detail?: DetailMap
  brightness?: BrightnessMap
  tints?: TintMap
  /** The coded light of the sensor, which a table that changes something about it needs. */
  sensor?: Pixels
}

/** The pixels of a picture, and what it is a part of. */
export interface Shown extends Cells {
  whole: Whole
}

/** Reads a map pixel by pixel, row by row, mixing the cells a pixel lies between. */
export function reader(cells: ArrayLike<number>, size: Cells, channels: number, { width, height, whole }: Shown) {
  const columns = between(whole.width, size.width, whole.left, width)
  const rows = between(whole.height, size.height, whole.top, height)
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
type Step = (light: Float64Array, own: number, amounts: Amounts) => number
interface Layer {
  row: (row: number) => void
  step: (column: number) => Step
}

function evenly({ even }: Local, map: LightMap, size: Shown): Layer {
  const cell = reader(map.cells, map, 3, size)
  const step: Step = (_, own, { exposure }) => {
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

function detailed(map: DetailMap, space: Space, size: Shown): Layer {
  const small = fitting(map.fine, { width: Math.round(size.whole.width), height: Math.round(size.whole.height) })
  const cell = reader(map.cells, map, 4, size)
  const fine = reader(small.cells, small, 2, size)
  const { air, lost } = map
  const [red, green, blue] = LUMINANCE[space]
  const whole = dot(LUMINANCE[space], air)
  /** A channel without so much `more` haze than light. What is as bright as the haze itself stays as it is. */
  const clear = (channel: number, haze: number, more: number) => {
    const below = Math.max(haze - channel, 0)
    const veil = (more * below * below) / (below + EDGE * haze)
    return channel - (veil * channel) / Math.sqrt(Math.sqrt(channel ** 4 + (veil / DENSE) ** 4 + 1e-12))
  }
  const step: Step = (light, own, { texture, clarity, dehaze }) => {
    const area = cell.at(0) * own + cell.at(1)
    const off = own - area
    const skin = SPARED * (fine.at(1) / 255)
    const stronger = (clarity * CLARITY * off) / Math.sqrt(1 + (off / CLEAR) ** 2)
    const finer = texture * (texture > 0 ? TEXTURE : SMOOTHED) * COARSE * ((fine.at(0) - 128) / 127)
    if (dehaze > 0) {
      const part = CLEARED * dehaze * Math.min(Math.max(cell.at(2) * area + cell.at(3), 0), 1)
      const more = part / (1 - part)
      const grey = light[0] * red + light[1] * green + light[2] * blue
      const scale = clear(grey, whole, more) / (grey + 1e-6)
      for (let index = 0; index < 3; index += 1) {
        const plain = light[index] * scale
        light[index] = plain + (clear(light[index], air[index], more) - plain) * TINTED
      }
    } else if (dehaze < 0) {
      for (let index = 0; index < 3; index += 1) light[index] += (air[index] - light[index]) * HAZED * -dehaze
    }
    const repaid = REPAID * lost * Math.max(dehaze, 0)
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

/** Reads the coded light of the sensor row by row, 0 to 255 a channel. */
function coded({ data, width, height }: Pixels, size: Shown) {
  const { whole } = size
  if (width === size.width && height === size.height && whole.width === width && whole.height === height) {
    let start = 0
    return {
      row: (row: number) => {
        start = 4 * width * row
      },
      read: (into: Float64Array, column: number) => {
        const at = start + 4 * column
        into[0] = data[at]
        into[1] = data[at + 1]
        into[2] = data[at + 2]
      },
    }
  }
  const { row, column: seek, at } = reader(data, { width, height }, 4, size)
  return {
    row,
    read: (into: Float64Array, column: number) => {
      seek(column)
      for (let channel = 0; channel < 3; channel += 1) into[channel] = at(channel)
    },
  }
}

/** Changes light by that of the sensor at the same place, 0 to 255, as far as there is a table for it. */
function relighter(relight: Table | undefined) {
  if (!relight) return (into: Float64Array, light: Float64Array) => into.set(light)
  const last = relight.size - 1
  // One more than there are levels, to mix the last one with.
  const places = Float32Array.from({ length: 257 }, (_, level) => shape(relight, level / 255) * last)
  const placeOf = (code: number) => {
    const low = code | 0
    return places[low] + (places[low + 1] - places[low]) * (code - low)
  }
  return (into: Float64Array, light: Float64Array, code: Float64Array) => {
    put(relight, into, 0, placeOf(code[0]), placeOf(code[1]), placeOf(code[2]))
    for (let channel = 0; channel < 3; channel += 1) {
      const changed = ((light[channel] + LEAST) * into[channel]) / 255 - LEAST
      into[channel] = Math.min(Math.max(changed, 0), 1)
    }
  }
}

/** Leads from light to the places in a table, once it is brighter by a factor. */
function placer(table: Table, exposure: number) {
  const last = table.size - 1
  // One more than there are roots, to mix the last one with.
  const places = Float32Array.from(
    { length: ROOTS + 2 },
    (_, root) => shape(table, encode(Math.min(root / ROOTS, 1) ** 2)) * last,
  )
  const placeOf = (light: number) => {
    const root = Math.sqrt(Math.min(light, 1)) * ROOTS
    const low = Math.floor(root)
    return places[low] + (places[low + 1] - places[low]) * (root - low)
  }
  const brighter = 2 ** exposure
  return (into: Uint8ClampedArray | Float64Array, index: number, light: Float64Array, gain: number) => {
    // White stays white, whatever the gain.
    const most = Math.min(Math.max(light[0], light[1], light[2]) * brighter, 1)
    const factor = gain / (1 + most * (gain - 1))
    put(table, into, index, placeOf(light[0] * factor), placeOf(light[1] * factor), placeOf(light[2] * factor))
  }
}

/** Tells how much of each mask is at a pixel, and what they make of it. */
function masked(
  { layers, coverage }: MaskLayers,
  photo: Local,
  { brightness, tints }: Maps,
  subjects: readonly SubjectMap[],
  /** Which of `subjects` each mask is of. */
  places: readonly number[],
  size: Shown,
) {
  const planes = coverage.planes.map((cells) => reader(cells, coverage, PER_PLANE, size))
  const wholes = (coverage.ofSubject ?? []).map((cells) => reader(cells, coverage, PER_PLANE, size))
  const found = subjects.map((subject) => reader(subject.cells, subject, FOLLOWED, size))
  const shares = new Float64Array(subjects.length)
  const bright = brightness && reader(brightness.cells, brightness, 2, size)
  const tinted = tints && reader(tints.cells, tints, TINT_CHANNELS, size)
  const rows = layers.map(({ color }) => color && rowsOf(color))
  const puts = layers.map(({ table, exposure }) => placer(table, exposure))
  const relights = layers.map(({ relight }) => relighter(relight))
  const parts = new Float64Array(layers.length)
  const amounts: Amounts = { ...photo }
  const color = new Float64Array(3)
  const changed = new Float64Array(3)
  let covers = false
  const within = (amount: number, most: number) => Math.min(Math.max(amount, -most), most)
  return {
    row: (row: number) => {
      for (const plane of planes) plane.row(row)
      for (const plane of wholes) plane.row(row)
      for (const subject of found) subject.row(row)
      bright?.row(row)
      tinted?.row(row)
    },
    /** The amounts of a pixel with this `light`, which is `luminance` in all. */
    amountsAt: (column: number, light: Float64Array, luminance: number): Amounts => {
      for (const plane of planes) plane.column(column)
      for (const plane of wholes) plane.column(column)
      bright?.column(column)
      tinted?.column(column)
      covers = false
      let [red, yellow] = [0, 0]
      const [r, g, b] = [Math.sqrt(light[0]), Math.sqrt(light[1]), Math.sqrt(light[2])]
      for (const [index, subject] of found.entries()) {
        subject.column(column)
        shares[index] = partOf(subject.at(0) * r + subject.at(1) * g + subject.at(2) * b + subject.at(3))
      }
      if (tinted) {
        red = tinted.at(0) * r + tinted.at(1) * g + tinted.at(2) * b + tinted.at(3)
        yellow = tinted.at(4) * r + tinted.at(5) * g + tinted.at(6) * b + tinted.at(7)
      }
      for (const [index, { range, color: colors }] of layers.entries()) {
        const [plane, channel] = [Math.floor(index / PER_PLANE), index % PER_PLANE]
        const none = planes[plane].at(channel)
        const there = places[index] < 0 ? 0 : shares[places[index]]
        let part = (there > 0 ? none + there * (wholes[plane].at(channel) - none) : none) / 255
        if (range && bright && part > 0) part *= leaves(range, bright.at(0) * Math.sqrt(luminance) + bright.at(1))
        const own = rows[index]
        if (own && tinted && part > 0) part *= leavesTint(own, colors?.inverted ?? false, red, yellow)
        parts[index] = part
        covers ||= part > 0
      }
      if (!covers) return photo
      amounts.texture = photo.texture
      amounts.clarity = photo.clarity
      amounts.dehaze = photo.dehaze
      amounts.exposure = photo.exposure
      for (const [index, { more }] of layers.entries()) {
        amounts.texture += parts[index] * more.texture
        amounts.clarity += parts[index] * more.clarity
        amounts.dehaze += parts[index] * more.dehaze
        amounts.exposure += parts[index] * more.exposure
      }
      // Two masks may lead beyond the ends together.
      amounts.texture = within(amounts.texture, 1)
      amounts.clarity = within(amounts.clarity, 1)
      amounts.dehaze = within(amounts.dehaze, 1)
      amounts.exposure = within(amounts.exposure, MAX_EXPOSURE)
      return amounts
    },
    /** Moves `result`, which the table of the photo made of the pixel, towards what those of the masks do. */
    mix: (result: Float64Array, light: Float64Array, code: Float64Array, gain: number) => {
      if (!covers) return
      const [red, green, blue] = result
      for (const [index, part] of parts.entries()) {
        if (part === 0) continue
        relights[index](changed, light, code)
        puts[index](color, 0, changed, gain)
        result[0] += part * (color[0] - red)
        result[1] += part * (color[1] - green)
        result[2] += part * (color[2] - blue)
      }
    },
  }
}

/**
 * Gives a picture its light and colour as the server does, but for a vignette. `maps` are of the photo it is a copy of, or
 * a part as `whole` tells, in any size; those that are missing are made of the picture itself.
 */
export function drawPicture(lut: Lut, picture: Pixels, maps: Maps = {}, whole = wholeOf(picture)): void {
  const { local } = lut
  const { data, width, height, colorSpace: space = 'srgb' } = picture
  if (!local) {
    drawThrough(lut, data)
    return
  }
  const shown = { width, height, whole }
  const layers = [
    ...(needsDetail(lut) ? [detailed(maps.detail ?? detailMap(picture), space, shown)] : []),
    ...(needsLight(lut) ? [evenly(local, maps.light ?? lightMap(picture), shown)] : []),
  ]
  const ranges = {
    brightness: needsBrightness(lut) ? (maps.brightness ?? brightnessMap(picture)) : undefined,
    tints: needsTints(lut) ? (maps.tints ?? tintMap(picture)) : undefined,
  }
  const masks = lut.masks && masked(lut.masks, local, ranges, subjectsFor(lut), subjectPlaces(lut), shown)
  // The light of the sensor has what a darker photo shows.
  const place = placer(lut, maps.sensor ? Math.max(local.exposure, 0) : local.exposure)
  const relight = relighter(lut.relight)
  const sensor = maps.sensor && coded(maps.sensor, shown)
  const lightAt = lightOf(picture)
  const light = new Float64Array(3)
  const code = new Float64Array(3)
  const changed = new Float64Array(3)
  const result = new Float64Array(3)
  let index = 0
  for (let row = 0; row < height; row += 1) {
    for (const layer of layers) layer.row(row)
    masks?.row(row)
    sensor?.row(row)
    for (let column = 0; column < width; column += 1) {
      const luminance = lightAt(index)
      light[0] = LEVELS[data[index]]
      light[1] = LEVELS[data[index + 1]]
      light[2] = LEVELS[data[index + 2]]
      const amounts = masks?.amountsAt(column, light, luminance) ?? local
      let gain = 1
      if (layers.length > 0) {
        const own = stops(luminance)
        let more = 0
        for (const layer of layers) more += layer.step(column)(light, own, amounts)
        gain = 2 ** more
      }
      if (sensor) {
        sensor.read(code, column)
        relight(changed, light, code)
      } else changed.set(light)
      if (masks) {
        place(result, 0, changed, gain)
        masks.mix(result, light, code, gain)
        data[index] = result[0]
        data[index + 1] = result[1]
        data[index + 2] = result[2]
      } else place(data, index, changed, gain)
      index += 4
    }
  }
}
