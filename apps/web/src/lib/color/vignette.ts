import { VIGNETTE } from '@/lib/adjustments'
import type { Vignette } from '@/lib/api/schema.gen'

import { type Pixels, smooth } from './grid'

/*
 * Darker or brighter corners of a finished picture, by where a pixel is in what the crop leaves. The crate `elea-color`
 * (`vignette.rs`) defines them, and this is tested against its `detail-cases.json`.
 */

const DEPTH = 0.8
const NEAR = 0.35
const FAR = 1.05
const HARD = 0.02
const SOFT = 0.7
const SQUARE = 6

/** How much of a pixel goes in the corners of a picture, or comes to it of what it lacks to white: 0 to 1 by its place. */
function corners(vignette: Vignette, width: number, height: number): (column: number, row: number) => number {
  const { amount, midpoint, feather, roundness } = { ...VIGNETTE, ...vignette }
  const round = Math.max(roundness, 0) / 100
  const power = 2 + (SQUARE * Math.max(-roundness, 0)) / 100
  const side = (length: number) => (1 + (length / Math.max(width, height) - 1) * round) ** power
  const whole = side(width) + side(height)
  const edge = NEAR + ((FAR - NEAR) * midpoint) / 100
  const reach = HARD + ((SOFT - HARD) * feather) / 100
  const line = (length: number) =>
    Float32Array.from({ length }, (_, at) => {
      const place = Math.abs(((at + 0.5) / length) * 2 - 1)
      return (side(length) / whole) * place ** power
    })
  const [columns, rows] = [line(width), line(height)]
  const depth = (DEPTH * Math.abs(amount)) / 100
  return (column, row) => {
    const far = (columns[column] + rows[row]) ** (1 / power)
    return depth * smooth((far - edge + reach) / (2 * reach))
  }
}

const goalOf = ({ amount = 0 }: Vignette) => (amount > 0 ? 255 : 0)

/** Changes the corners of a picture as the server does. */
export function drawVignette({ data, width, height }: Pixels, vignette: Vignette): void {
  const partAt = corners(vignette, width, height)
  const goal = goalOf(vignette)
  let index = 0
  for (let row = 0; row < height; row += 1) {
    for (let column = 0; column < width; column += 1) {
      const part = partAt(column, row)
      for (let channel = index; channel < index + 3; channel += 1) data[channel] += (goal - data[channel]) * part
      index += 4
    }
  }
}

/** The same as a picture to lay over one of any size that has this shape. */
export function vignetteOver(vignette: Vignette, width: number, height: number): ImageData {
  const over = new ImageData(width, height)
  const partAt = corners(vignette, width, height)
  over.data.fill(goalOf(vignette))
  for (let index = 0; index < width * height; index += 1) {
    over.data[4 * index + 3] = 255 * partAt(index % width, Math.floor(index / width))
  }
  return over
}
