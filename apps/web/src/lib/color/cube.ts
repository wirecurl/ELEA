import type { Rgb } from './space'

/** The table of an imported look over encoded sRGB. */
export interface Cube {
  dimensions: 1 | 3
  /** Steps per side. */
  size: number
  /** The colours of the first and the last step. */
  low: Rgb
  high: Rgb
  /** Red, green and blue of each step in turn; red runs fastest. */
  values: Float32Array
}

const MAGIC = 'ELUT'
const HEADER = 12

/** Reads the bytes of `GET /api/luts/{sha256}`; `undefined` when they are something else. */
export function readCube(bytes: ArrayBuffer): Cube | undefined {
  if (bytes.byteLength < HEADER || new TextDecoder('latin1').decode(bytes.slice(0, 4)) !== MAGIC) return undefined
  const view = new DataView(bytes)
  const [dimensions, size] = [view.getUint32(4, true), view.getUint32(8, true)]
  if ((dimensions !== 1 && dimensions !== 3) || size < 2) return undefined
  if (bytes.byteLength !== HEADER + 12 * (2 + size ** dimensions)) return undefined
  const numbers = new Float32Array((bytes.byteLength - HEADER) / 4)
  numbers.forEach((_, index) => (numbers[index] = view.getFloat32(HEADER + 4 * index, true)))
  return {
    dimensions,
    size,
    low: [numbers[0], numbers[1], numbers[2]],
    high: [numbers[3], numbers[4], numbers[5]],
    values: numbers.subarray(6),
  }
}

/** What an encoded colour becomes. One outside the domain counts as the nearest in it. */
export function through({ dimensions, size, low, high, values }: Cube, color: Rgb): Rgb {
  const place = (channel: 0 | 1 | 2) =>
    Math.min(Math.max((color[channel] - low[channel]) / (high[channel] - low[channel]), 0), 1) * (size - 1)
  const [red, green, blue] = [place(0), place(1), place(2)]
  if (dimensions === 3) return tetrahedral(values, size, red, green, blue)
  const along = (at: number, channel: number) => {
    const index = Math.min(Math.floor(at), size - 2)
    const [before, after] = [values[3 * index + channel], values[3 * index + 3 + channel]]
    return before + (after - before) * (at - index)
  }
  return [along(red, 0), along(green, 1), along(blue, 2)]
}

/**
 * Between the corners of the tetrahedron a place in the cube lies in, in steps along its sides. Greys lie on an edge
 * that all of them share, so greys never take on the colour of the corners beside them.
 */
export function tetrahedral(values: Float32Array, size: number, red: number, green: number, blue: number): Rgb {
  const [cellRed, cellGreen, cellBlue] = [red, green, blue].map((place) => Math.min(Math.floor(place), size - 2))
  const axes = [
    { part: red - cellRed, step: 3 },
    { part: green - cellGreen, step: 3 * size },
    { part: blue - cellBlue, step: 3 * size * size },
  ].toSorted((a, b) => b.part - a.part)
  let corner = 3 * (cellRed + size * (cellGreen + size * cellBlue))
  const result: [number, number, number] = [values[corner], values[corner + 1], values[corner + 2]]
  for (const { part, step } of axes) {
    for (const channel of [0, 1, 2] as const) {
      result[channel] += part * (values[corner + step + channel] - values[corner + channel])
    }
    corner += step
  }
  return result
}
