import { keepPreviousData, useInfiniteQuery } from '@tanstack/react-query'
import { useEffect } from 'react'

import { isApiError, isTransient, NETWORK_ERROR } from '@/lib/api/client'
import { fittedStylesQuery } from '@/lib/api/endpoints'
import type { Adjustments, PhotoEdit } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import type { Style } from '@/lib/presets'

/** Why styles are not fitted to a photo, for now or at all. */
export type FittingProblem = 'offline' | 'notReady' | 'failed'

const RETRY_MS = 3_000

const isNotReady = (error: unknown) => isApiError(error, 'not_ready')

/**
 * What light and colour of a photo become with all of each of `styles`, found by the server. `edit` has light and
 * colour without a style. What was found for them before they changed is shown until there is more, but `isCurrent`
 * tells that it must not be laid on. What may pass is tried again for as long as it takes.
 */
export function useFittedStyles(assetId: string, edit: PhotoEdit | undefined, styles: readonly Style[]) {
  const presets = styles.flatMap(({ preset }) => preset?.id ?? [])
  const looks = styles.some(({ settings, preset }) => !preset && settings.look)
  const query = useInfiniteQuery({
    ...fittedStylesQuery(assetId, edit ?? UNEDITED, looks, presets),
    enabled: edit !== undefined,
    placeholderData: keepPreviousData,
    retry: (_, error) => isTransient(error) || isNotReady(error),
    retryDelay: RETRY_MS,
  })
  const { hasNextPage, isFetching, isError, fetchNextPage } = query
  useEffect(() => {
    if (hasNextPage && !isFetching && !isError) void fetchNextPage()
  }, [hasNextPage, isFetching, isError, fetchNextPage])

  const parts = query.data?.pages ?? []
  const error = query.error ?? query.failureReason
  return {
    of: ({ id, settings, preset }: Style): Adjustments | undefined => {
      if (preset) return parts.find(({ presets: found }) => Object.hasOwn(found, id))?.presets[id]
      const [first] = parts
      return settings.look ? first?.looks[settings.look.name] : first?.correction
    },
    isCurrent: !query.isPlaceholderData,
    problem: problemOf(error, query.fetchStatus === 'paused'),
  }
}

function problemOf(error: Error | null, paused: boolean): FittingProblem | undefined {
  if (paused || isApiError(error, NETWORK_ERROR)) return 'offline'
  if (isNotReady(error)) return 'notReady'
  return error ? 'failed' : undefined
}
