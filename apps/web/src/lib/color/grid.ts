import { clamp, decode, LUMINANCE, type Space } from './space'

/** What the maps of a photo are made with, as in `grid.rs` of the crate `elea-color`. */

/** 18 % grey in stops, from where all others count. */
export const MIDDLE = -2.47
/** Added to all light, so that noise in black does not count. */
export const BLACK = 0.002

/** Without a space, which not every browser tells, their numbers are of sRGB. */
export type Pixels = Pick<ImageData, 'data' | 'width' | 'height'> & Partial<Pick<ImageData, 'colorSpace'>>
export type Values = Float32Array<ArrayBuffer>

export interface Cells {
  width: number
  height: number
}

/** Where a picture lies in a larger one it is a part of: how large that is, and where in it the picture begins. */
export interface Whole extends Cells {
  left: number
  top: number
}

/** Of a picture that is a part of none. */
export const wholeOf = ({ width, height }: Cells): Whole => ({ width, height, left: 0, top: 0 })

export function smooth(value: number): number {
  const x = clamp(value)
  return x * x * (3 - 2 * x)
}

export const stops = (light: number): number => Math.log2(light + BLACK) - MIDDLE

export const LEVELS = Float64Array.from({ length: 256 }, (_, level) => decode(level / 255))

/** What each level of red, green and blue adds to the light of a pixel. */
const addedIn = (space: Space) => LUMINANCE[space].map((part) => LEVELS.map((light) => light * part))
const ADDED: Record<Space, Float64Array[]> = { srgb: addedIn('srgb'), 'display-p3': addedIn('display-p3') }

/** Tells the light of the pixel of a picture whose numbers begin at an index. */
export function lightOf({ data, colorSpace = 'srgb' }: Pixels): (index: number) => number {
  const [red, green, blue] = ADDED[colorSpace]
  return (index) => red[data[index]] + green[data[index + 1]] + blue[data[index + 2]]
}

/** How large a map is whose longer side is to have `most` cells: no more than there are pixels. */
export function cellsOf({ width, height }: Cells, most: number): Cells {
  const long = Math.max(width, height)
  const cells = (side: number) => Math.max(1, Math.floor((side * Math.min(most, long)) / long))
  return { width: cells(width), height: cells(height) }
}

/** For each of `of` pixels the two of `cells` it lies in, and which part of each it covers. */
const covered = (of: number, cells: number) =>
  Array.from({ length: of }, (_, pixel) => {
    const first = Math.floor((pixel * cells) / of)
    const last = Math.floor(((pixel + 1) * cells - 1) / of)
    const second = last > first ? ((pixel + 1) * cells - last * of) / of : 0
    return { first, last, second, rest: cells / of - second }
  })

/**
 * For each of `count` of `of` pixels the two of `cells` its middle lies between and how far it is towards the second;
 * `from` is the first of these pixels.
 */
export const between = (of: number, cells: number, from = 0, count = of) =>
  Array.from({ length: count }, (_, pixel) => {
    const place = Math.min(Math.max(((from + pixel + 0.5) / of) * cells - 0.5, 0), cells - 1)
    const first = Math.floor(place)
    return { first, second: Math.min(first + 1, cells - 1), part: place - first }
  })

/** The means of the areas of a picture, `channels` numbers a cell; `at` tells those of a pixel. */
export function means(from: Cells, to: Cells, channels: number, at: (pixel: number, channel: number) => number) {
  const columns = covered(from.width, to.width)
  const sums = new Float64Array(channels * to.width * to.height)
  const line = new Float64Array(channels * to.width)
  let pixel = 0
  for (const { first, last, second, rest } of covered(from.height, to.height)) {
    line.fill(0)
    for (const column of columns) {
      const [left, right] = [channels * column.first, channels * column.last]
      for (let channel = 0; channel < channels; channel += 1) {
        const value = at(pixel, channel)
        line[left + channel] += value * column.rest
        line[right + channel] += value * column.second
      }
      pixel += 1
    }
    const [above, below] = [first * line.length, last * line.length]
    for (let index = 0; index < line.length; index += 1) {
      sums[above + index] += line[index] * rest
      sums[below + index] += line[index] * second
    }
  }
  return Float32Array.from(sums)
}

/** The mean of the square around each value, less of it at the borders. */
export function blurred(values: Values, width: number, radius: number): Values {
  const height = values.length / width
  const lines = new Float32Array(values.length)
  const before = new Float64Array(width + 1)
  for (let start = 0; start < values.length; start += width) {
    for (let at = 0; at < width; at += 1) before[at + 1] = before[at] + values[start + at]
    for (let at = 0; at < width; at += 1) {
      const [from, to] = [Math.max(at - radius, 0), Math.min(at + radius + 1, width)]
      lines[start + at] = (before[to] - before[from]) / (to - from)
    }
  }
  const result = new Float32Array(values.length)
  const sums = new Float64Array(width)
  let [seenFrom, seenTo] = [0, 0]
  for (let row = 0; row < height; row += 1) {
    const [from, to] = [Math.max(row - radius, 0), Math.min(row + radius + 1, height)]
    for (; seenTo < to; seenTo += 1) {
      for (let at = 0; at < width; at += 1) sums[at] += lines[seenTo * width + at]
    }
    for (; seenFrom < from; seenFrom += 1) {
      for (let at = 0; at < width; at += 1) sums[at] -= lines[seenFrom * width + at]
    }
    for (let at = 0; at < width; at += 1) result[row * width + at] = sums[at] / (to - from)
  }
  return result
}

/**
 * How `target` follows from `guide` in the areas around each place, as slopes and offsets. Differences of the guide below
 * `detail`, which is squared, make no edges.
 */
export function guided(guide: Values, target: Values, width: number, radius: number, detail: number) {
  const blur = (values: Values) => blurred(values, width, radius)
  const [guides, targets] = [blur(guide), blur(target)]
  const squares = blur(guide.map((value) => value * value))
  const both = blur(guide.map((value, index) => value * target[index]))
  const slopes = guides.map((mean, index) => {
    const spread = Math.max(squares[index] - mean * mean, 0)
    return (both[index] - mean * targets[index]) / (spread + detail)
  })
  const offsets = guides.map((mean, index) => targets[index] - slopes[index] * mean)
  return { slopes: blur(slopes), offsets: blur(offsets) }
}

/** How many numbers a cell has for each target that follows three guides. */
export const FOLLOWED = 4

/**
 * As {@link guided}, by three guides at once: for each target in turn what the guides are multiplied with and what is
 * added.
 */
export function followed(
  guides: readonly Values[],
  targets: readonly Values[],
  width: number,
  radius: number,
  detail: number,
): Values {
  const count = guides[0].length
  const blur = (values: Values) => blurred(values, width, radius)
  const product = (one: Values, other: Values) => blur(one.map((value, cell) => value * other[cell]))
  const [r, g, b] = guides.map(blur)
  const [rr, rg, rb] = guides.map((guide) => product(guides[0], guide))
  const [gg, gb] = [product(guides[1], guides[1]), product(guides[1], guides[2])]
  const bb = product(guides[2], guides[2])
  const cells = new Float32Array(FOLLOWED * targets.length * count)
  for (const [part, target] of targets.entries()) {
    const means = blur(target)
    const [tr, tg, tb] = guides.map((guide) => product(guide, target))
    const rows = Array.from({ length: FOLLOWED }, () => new Float32Array(count))
    const [forRed, forGreen, forBlue, more] = rows
    for (let cell = 0; cell < count; cell += 1) {
      const [mr, mg, mb, middle] = [r[cell], g[cell], b[cell], means[cell]]
      const vrr = rr[cell] - mr * mr + detail
      const vrg = rg[cell] - mr * mg
      const vrb = rb[cell] - mr * mb
      const vgg = gg[cell] - mg * mg + detail
      const vgb = gb[cell] - mg * mb
      const vbb = bb[cell] - mb * mb + detail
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
    for (const [index, values] of rows.map(blur).entries()) {
      for (let cell = 0; cell < count; cell += 1)
        cells[FOLLOWED * (targets.length * cell + part) + index] = values[cell]
    }
  }
  return cells
}

/** The cells between which a row of the picture lies, mixed into `line`. */
export function mixRow(
  line: Float64Array,
  cells: ArrayLike<number>,
  { first, second, part }: ReturnType<typeof between>[number],
): void {
  const [above, below] = [first * line.length, second * line.length]
  for (let at = 0; at < line.length; at += 1) {
    line[at] = cells[above + at] + (cells[below + at] - cells[above + at]) * part
  }
}
