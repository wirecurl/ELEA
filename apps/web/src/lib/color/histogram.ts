export const BINS = 64

/** How many pixels have each value of a channel, for red, green and blue, as parts of the fullest inner bin. */
export function histogram(pixels: Uint8ClampedArray): [number[], number[], number[]] {
  const counts = [0, 1, 2].map(() => new Array<number>(BINS).fill(0))
  for (let index = 0; index < pixels.length; index += 4) {
    for (let channel = 0; channel < 3; channel += 1) counts[channel][(pixels[index + channel] * BINS) >> 8] += 1
  }
  // Clipped black and white would press everything else flat.
  const most = Math.max(1, ...counts.flatMap((channel) => channel.slice(1, -1)))
  const [red, green, blue] = counts.map((channel) => channel.map((count) => Math.min(count / most, 1)))
  return [red, green, blue]
}
