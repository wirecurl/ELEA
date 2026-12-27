import { useEffect, useState } from 'react'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import { withSpots } from '@/lib/retouch/retouched'
import { toastError } from '@/lib/toast-error'

/** The photo in `image` with its spots: without them until they are drawn, or as it was before they changed. */
export function useWithSpots(image: HTMLImageElement | undefined, spots: readonly RetouchSpot[]): Source | undefined {
  const [drawn, setDrawn] = useState<{ image: HTMLImageElement; picture: Source }>()
  useEffect(() => {
    if (!image || spots.length === 0) return
    let isWanted = true
    withSpots(image, spots).then(
      (picture) => isWanted && setDrawn({ image, picture }),
      (error: unknown) => isWanted && toastError(error),
    )
    return () => {
      isWanted = false
    }
  }, [image, spots])
  return spots.length > 0 && drawn && drawn.image === image ? drawn.picture : image
}
