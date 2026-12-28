import type { Source } from './painter'
import type { Space } from './space'

/** Those that were drawn from a photo in Display P3. Of any other picture the numbers count that it has in sRGB. */
const wide = new WeakSet<Source>()

export const spaceOf = (source: Source): Space => (wide.has(source) ? 'display-p3' : 'srgb')

/** Has all that is drawn from a canvas be drawn in Display P3, as the server draws a photo whose file has more than sRGB. */
export function countAsWide(canvas: HTMLCanvasElement): HTMLCanvasElement {
  wide.add(canvas)
  return canvas
}

/** Has a picture be drawn from in the space of the one it was made of. */
export function alike<S extends Source>(made: S, source: Source): S {
  if (wide.has(source)) wide.add(made)
  return made
}
