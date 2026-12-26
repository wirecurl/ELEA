import { enlargement, type Projection } from '@/lib/projection'

/** How many pixels a side may meet in one before a smaller picture is needed, as a power of two. */
const SPARED = 0.5

/** How often a picture is to be halved to {@link warp} it where `met` of its pixels a side meet in one. */
export const halvings = (met: number): number => Math.max(0, Math.log2(met) - SPARED)

/**
 * Draws a picture through a projection, which a canvas cannot. `back` leads from the pixels of `target` to those of the
 * first of `levels`; each further one is the same picture half as large, for the parts that get smaller.
 */
export function warp(levels: readonly ImageData[], back: Projection, target: ImageData): void {
  const [[a, b, c], [d, e, f], [g, h, i]] = back
  const { data, width, height } = target
  const [{ width: whole, height: tall }] = levels
  // How many pixels a side meet in one of the target where the last number of the projection is 1.
  const met = enlargement(back, { x: 0, y: 0 }) * i ** 1.5
  // The last number of the projection from which on the first picture will do.
  const near = (met / 2 ** SPARED) ** (2 / 3)
  for (let row = 0, place = 0; row < height; row += 1) {
    const y = row + 0.5
    for (let column = 0; column < width; column += 1, place += 4) {
      const x = column + 0.5
      const depth = g * x + h * y + i
      const fromX = (a * x + b * y + c) / depth / whole
      const fromY = (d * x + e * y + f) / depth / tall
      const level = depth >= near ? 0 : Math.min(halvings(met / depth ** 1.5), levels.length - 1)
      let red = 0
      let green = 0
      let blue = 0
      // At most two pictures, each for the part by which the level is close to its own.
      for (let index = Math.floor(level); index < level + 1 && index < levels.length; index += 1) {
        const weight = 1 - Math.abs(level - index)
        const from = levels[index]
        const pixels = from.data
        const across = Math.min(Math.max(fromX * from.width - 0.5, 0), from.width - 1)
        const down = Math.min(Math.max(fromY * from.height - 0.5, 0), from.height - 1)
        const left = Math.floor(across)
        const top = Math.floor(down)
        const first = (top * from.width + left) * 4
        const second = left + 1 < from.width ? first + 4 : first
        const under = top + 1 < from.height ? from.width * 4 : 0
        const right = across - left
        const below = (down - top) * weight
        const above = weight - below
        const q = right * above
        const p = above - q
        const s = right * below
        const r = below - s
        red += pixels[first] * p + pixels[second] * q + pixels[first + under] * r + pixels[second + under] * s
        green +=
          pixels[first + 1] * p +
          pixels[second + 1] * q +
          pixels[first + under + 1] * r +
          pixels[second + under + 1] * s
        blue +=
          pixels[first + 2] * p +
          pixels[second + 2] * q +
          pixels[first + under + 2] * r +
          pixels[second + under + 2] * s
      }
      data[place] = red
      data[place + 1] = green
      data[place + 2] = blue
      data[place + 3] = 255
    }
  }
}
