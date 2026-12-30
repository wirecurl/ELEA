import { useMemo } from 'react'

import type { RedEye, RetouchSpot } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import { type Retouch, withRetouch } from '@/lib/retouch/retouched'
import { toastError } from '@/lib/toast-error'

import { useFollowing } from './use-following'

interface Wanted extends Retouch {
  image: Source
}

const draw = ({ image, ...retouch }: Wanted): Promise<Source> =>
  withRetouch(image, retouch).catch((error: unknown) => {
    toastError(error)
    return image
  })

/**
 * The photo in `image`, which may be exchanged for another picture of it, with its spots and eyes: without them until
 * they are drawn, or as it was before they or the picture changed.
 */
export function useWithRetouch(
  image: Source | undefined,
  retouch: readonly RetouchSpot[],
  eyes: readonly RedEye[],
): Source | undefined {
  const isRetouched = retouch.length > 0 || eyes.length > 0
  const wanted = useMemo(
    () => (image && isRetouched ? { image, retouch, eyes } : undefined),
    [image, isRetouched, retouch, eyes],
  )
  const drawn = useFollowing(wanted, draw)
  return wanted ? (drawn?.result ?? image) : image
}
