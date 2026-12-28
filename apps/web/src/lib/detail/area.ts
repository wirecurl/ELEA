/** Parts of a photo that are drawn alone begin at multiples of this, as in the crate `elea-detail`. */
export const GRID = 16
/** How far what a pixel becomes goes by those around it at most, a multiple of that. */
export const AROUND = 64

/** Where to begin to read a picture of `side` pixels, across or down, and how many, to draw `length` of them. */
export function readFor(start: number, length: number, side: number): [start: number, length: number] {
  const first = Math.max(start - (start % GRID) - AROUND, 0)
  return [first, Math.min(start + length + AROUND, side) - first]
}
