import { useMemo } from 'react'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import { withSpots } from '@/lib/retouch/retouched'
import { toastError } from '@/lib/toast-error'

import { useFollowing } from './use-following'

interface Wanted {
  image: Source
  spots: readonly RetouchSpot[]
}

const draw = ({ image, spots }: Wanted): Promise<Source> =>
  withSpots(image, spots).catch((error: unknown) => {
    toastError(error)
    return image
  })

/**
 * The photo in `image`, which may be exchanged for another picture of it, with its spots: without them until they are
 * drawn, or as it was before they or the picture changed.
 */
export function useWithSpots(image: Source | undefined, spots: readonly RetouchSpot[]): Source | undefined {
  const wanted = useMemo(() => (image && spots.length > 0 ? { image, spots } : undefined), [image, spots])
  const drawn = useFollowing(wanted, draw)
  return wanted ? (drawn?.result ?? image) : image
}
