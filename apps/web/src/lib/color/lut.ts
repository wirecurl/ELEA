import type { BrightnessRange, TintRange } from '@/lib/api/schema.gen'

import type { Coverage } from './coverage'
import type { Develop } from './develop'
import type { Source } from './painter'
import type { SubjectMap } from './subject'

/** The steps the table's sides are measured in. */
export const SHAPER = 256

/** The steps per side a photo is drawn with, as on the server, and those while a slider moves and for small pictures. */
export const LUT_SIZE = 65
export const FAST_LUT_SIZE = 33
export const SMALL_LUT_SIZE = 17

/** Amounts that count before the table, as parts of 1, and the exposure in stops. */
export interface Amounts {
  texture: number
  clarity: number
  dehaze: number
  exposure: number
}

/** What changes a pixel by what is around it. */
export interface Local extends Amounts {
  even: number
}

/**
 * What settings make of the encoded colours of a space, sampled in a cube.
 *
 * Its steps are not equal: along each side they lie closer where the settings change grey the most. The shaper leads from
 * a channel to its place along a side.
 */
export interface Table {
  size: number
  /** `SHAPER + 1` places, 0 to 1. */
  shaper: Float32Array<ArrayBuffer>
  /** Red, green and blue of each step in turn; red runs fastest. */
  values: Float32Array<ArrayBuffer>
}

/** A mask as it is drawn: the photo moves towards what its table makes of it by as much of the mask as is there. */
export interface MaskLayer {
  /** Made with the settings of the photo and its own together, and with their exposure. */
  table: Table
  /** What it and the photo change about the light of the sensor together, as in {@link Lut}. */
  relight?: Table
  exposure: number
  /** What it adds to the amounts of the photo. */
  more: Amounts
  range?: BrightnessRange
  color?: TintRange
  /** The map of the subject it is of. */
  subject?: string
}

export interface MaskLayers {
  /** Their tables are all of one size. */
  layers: MaskLayer[]
  coverage: Coverage
}

/** The table of a photo, and what else its settings need. */
export interface Lut extends Table {
  /** Set when the settings also change what depends on the place, which comes before the table. */
  local?: Local
  /** Set along with `local` when the photo has masks that change something. */
  masks?: MaskLayers
  /**
   * From the coded light of the sensor to what each channel of the light of the photo is multiplied by, before the table.
   * That is then of the settings without what this does. Set along with `local`.
   */
  relight?: Table
  /** The coded light, of the whole photo in any size. Set when this or a mask changes something about it. */
  light?: Source
  /** Where the subjects of masks are in the photo, by their maps. A mask cannot be drawn without its own. */
  subjects?: ReadonlyMap<string, SubjectMap>
}

export function sample(develop: Develop, size: number): Table {
  const shaper = shaperOf(develop)
  const steps = Array.from({ length: size }, (_, step) => channelAt(shaper, step / (size - 1)))
  const values = new Float32Array(3 * size ** 3)
  let index = 0
  for (const blue of steps) {
    for (const green of steps) {
      for (const red of steps) {
        const color = develop([red, green, blue])
        values[index] = color[0]
        values[index + 1] = color[1]
        values[index + 2] = color[2]
        index += 3
      }
    }
  }
  return { size, shaper: Float32Array.from(shaper), values }
}

/** Half of a side goes by the channel itself, the other half by how much grey changes along it. */
function shaperOf(develop: Develop): number[] {
  const changes = [0]
  let before = develop([0, 0, 0])
  let change = 0
  for (let step = 1; step <= SHAPER; step += 1) {
    const grey = step / SHAPER
    const after = develop([grey, grey, grey])
    change += Math.abs(after[0] - before[0]) + Math.abs(after[1] - before[1]) + Math.abs(after[2] - before[2])
    changes.push(change)
    before = after
  }
  return changes.map((soFar, step) => (change > 0 ? (step / SHAPER + soFar / change) / 2 : step / SHAPER))
}

/** The channel that the shaper leads to `place`. */
function channelAt(shaper: readonly number[], place: number): number {
  const above = shaper.findIndex((value) => value > place)
  const index = (above === -1 ? SHAPER : Math.max(above, 1)) - 1
  const [low, high] = [shaper[index], shaper[index + 1]]
  return Math.min(Math.max((index + (place - low) / (high - low)) / SHAPER, 0), 1)
}

/** Where a channel, 0 to 1, lies along a side, 0 to 1. */
export function shape({ shaper }: Table, channel: number): number {
  const place = Math.min(Math.max(channel, 0), 1) * SHAPER
  const index = Math.min(Math.floor(place), SHAPER - 1)
  return shaper[index] + (shaper[index + 1] - shaper[index]) * (place - index)
}

/** Changes pixels of 8 bits per channel, red, green, blue and alpha in turn, as the server does. */
export function drawThrough(lut: Table, pixels: Uint8ClampedArray): void {
  const places = Float32Array.from({ length: 256 }, (_, level) => shape(lut, level / 255) * (lut.size - 1))
  for (let index = 0; index < pixels.length; index += 4) {
    put(lut, pixels, index, places[pixels[index]], places[pixels[index + 1]], places[pixels[index + 2]])
  }
}

/** Looks up the colour between the steps `r`, `g` and `b` of the table, 0 to 255, for the pixel that starts at `index`. */
export function put(
  { size, values }: Table,
  pixels: Uint8ClampedArray | Float64Array,
  index: number,
  r: number,
  g: number,
  b: number,
): void {
  const onGreen = 3 * size
  const onBlue = onGreen * size
  const cellRed = Math.min(r | 0, size - 2)
  const cellGreen = Math.min(g | 0, size - 2)
  const cellBlue = Math.min(b | 0, size - 2)
  const red = r - cellRed
  const green = g - cellGreen
  const blue = b - cellBlue
  const start = 3 * cellRed + onGreen * cellGreen + onBlue * cellBlue
  // The way from the first corner to the last one goes along the greatest part first.
  const most = Math.max(red, green, blue)
  const least = Math.min(red, green, blue)
  const middle = red + green + blue - most - least
  const one = red === most ? 3 : green === most ? onGreen : onBlue
  const two = 3 + onGreen + onBlue - (blue === least ? onBlue : green === least ? onGreen : 3)
  for (let channel = 0; channel < 3; channel += 1) {
    const at = start + channel
    pixels[index + channel] =
      255 *
      (values[at] * (1 - most) +
        values[at + one] * (most - middle) +
        values[at + two] * (middle - least) +
        values[at + 3 + onGreen + onBlue] * least)
  }
}
