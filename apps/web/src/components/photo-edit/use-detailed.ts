import { useEffect, useMemo, useState } from 'react'

import { detailOf } from '@/lib/adjustments'
import type { Adjustments } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import { withDetail } from '@/lib/detail/detailed'
import { toastError } from '@/lib/toast-error'

import { useFollowing } from './use-following'

/** How long the amounts have to rest. */
const REST_MS = 200

interface Wanted {
  source: Source
  settings: Adjustments
  width: number
}

const draw = ({ source, settings, width }: Wanted): Promise<Source> =>
  withDetail(source, settings, width).catch((error: unknown) => {
    toastError(error)
    return source
  })

/**
 * The photo in `source` with less noise and sharper, as `adjustments` have it; `width` is that of its file. Until that is
 * drawn, as it was before. When it `waits`, it only follows once the amounts rest: what is looked at closely is drawn
 * first then.
 */
export function useDetailed(
  source: Source | undefined,
  adjustments: Adjustments,
  width: number | undefined,
  waits: boolean,
): Source | undefined {
  const amounts = detailOf(adjustments)
  const { sharpness, noise, colorNoise } = adjustments
  const now = amounts && JSON.stringify({ sharpness, noise, colorNoise })
  const [rested, setRested] = useState(now)
  // From nothing to something it is on its way at once.
  if (now !== rested && !(waits && now && rested)) setRested(now)
  useEffect(() => {
    if (now === rested) return
    const rest = setTimeout(() => setRested(now), REST_MS)
    return () => clearTimeout(rest)
  }, [now, rested])

  const wanted = useMemo(
    () => (source && width && rested ? { source, settings: JSON.parse(rested), width } : undefined),
    [source, width, rested],
  )
  const drawn = useFollowing(wanted, draw)
  return wanted ? (drawn?.result ?? source) : source
}
