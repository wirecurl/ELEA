/** The characters of `TimelineBucket.aspects`, from the narrowest aspect ratio to the widest. */
const CODES = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
/** The character that stands for a square. */
const SQUARE = 32

/** The lowest ratio of each character after the first, multiplied out as the server does, so both agree to the bit. */
const BOUNDARIES: number[] = []
for (let boundary = 0.25547428716352916; BOUNDARIES.length < CODES.length - 1; boundary *= 1.0442737824274138) {
  BOUNDARIES.push(boundary)
}

/** The character of an asset with `aspectRatio` in `TimelineBucket.aspects`. */
export function aspectCode(aspectRatio: number): string {
  let low = 0
  let high = BOUNDARIES.length
  while (low < high) {
    const middle = (low + high) >> 1
    if (aspectRatio >= (BOUNDARIES[middle] ?? 0)) low = middle + 1
    else high = middle
  }
  return CODES.charAt(low)
}

/** The aspect ratio a character of `TimelineBucket.aspects` stands for; a square for one it does not know. */
export function aspectOf(code: string): number {
  const index = code.length === 1 ? CODES.indexOf(code) : -1
  return index < 0 ? 1 : 2 ** ((index - SQUARE) / 16)
}
