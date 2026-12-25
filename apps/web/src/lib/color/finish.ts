import type { Adjustments } from '@/lib/api/schema.gen'

import { drawGrain } from './grain'
import type { Pixels, Values } from './grid'
import { drawVignette } from './vignette'

/**
 * Gives a picture that has its light and colour and is cropped what comes last. `moves` is its grain, if that is known
 * already.
 */
export function finish(picture: Pixels, { vignette, grain }: Adjustments, moves?: Values): void {
  if (vignette?.amount) drawVignette(picture, vignette)
  if (grain?.amount) drawGrain(picture, grain, moves)
}
