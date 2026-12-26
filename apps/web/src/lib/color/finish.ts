import type { Adjustments } from '@/lib/api/schema.gen'

import { drawGrain, grainOf } from './grain'
import { type Pixels, type Values, wholeOf } from './grid'
import { drawVignette } from './vignette'

/**
 * Gives a picture that has its light and colour and is cropped what comes last, or the part of it that lies so in the
 * `whole`. `moves` is its grain, if that is known already.
 */
export function finish(
  picture: Pixels,
  { vignette, grain }: Adjustments,
  moves?: Values,
  whole = wholeOf(picture),
): void {
  if (vignette?.amount) drawVignette(picture, vignette, whole)
  if (grain?.amount) drawGrain(picture, grain, moves ?? grainOf(grain, picture, whole))
}
