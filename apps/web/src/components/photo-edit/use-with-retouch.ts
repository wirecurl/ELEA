import { useMemo } from 'react'

import type { RedEye, RetouchSpot } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import type { SensorLight } from '@/lib/relight/light'
import { healedLight, type Retouch, withRetouch } from '@/lib/retouch/retouched'
import { NO_SPOTS } from '@/lib/retouch/spots'
import { toastError } from '@/lib/toast-error'

import { useFollowing } from './use-following'

interface Wanted extends Retouch {
  image: Source
  light?: SensorLight
}

async function draw({ image, light, retouch = NO_SPOTS, eyes }: Wanted): Promise<Source> {
  const [healed] = await Promise.all([
    withRetouch(image, { retouch, eyes }).catch((error: unknown) => {
      toastError(error)
      return image
    }),
    light && healedLight(light, retouch),
  ])
  return healed
}

/**
 * The photo in `image`, which may be exchanged for another picture of it, with its spots and eyes: without them until
 * they are drawn, or as it was before they or the picture changed. The `light` it is drawn from gets its spots at the
 * same time, so that nothing waits for them later.
 */
export function useWithRetouch(
  image: Source | undefined,
  retouch: readonly RetouchSpot[],
  eyes: readonly RedEye[],
  light?: SensorLight,
): Source | undefined {
  const isRetouched = retouch.length > 0 || eyes.length > 0
  const wanted = useMemo(
    () => (image && isRetouched ? { image, light, retouch, eyes } : undefined),
    [image, light, isRetouched, retouch, eyes],
  )
  const drawn = useFollowing(wanted, draw)
  return wanted ? (drawn?.result ?? image) : image
}
