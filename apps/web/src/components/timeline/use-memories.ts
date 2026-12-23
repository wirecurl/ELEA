import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'

import { useToday } from '@/hooks/use-today'
import { memoriesQuery } from '@/lib/api/endpoints'
import type { TimelineScope } from '@/lib/api/schema.gen'

/**
 * Today's memories in `scope`, or none without one. `waiting` holds until the server first answered or failed, so a
 * grid below them can wait as well and is not pushed down; a new day or a later attempt never brings it back.
 */
export function useMemories(scope: TimelineScope | undefined) {
  const date = useToday()
  const { data, isLoading, isFetched } = useQuery({
    ...memoriesQuery(scope ?? 'all', date),
    enabled: scope !== undefined,
    // The memories of the day before stay until those of the new day are here.
    placeholderData: (previous, query) => (query?.queryKey[2] === scope ? previous : undefined),
  })
  const [settled, setSettled] = useState<TimelineScope>()
  if (isFetched && settled !== scope) setSettled(scope)
  return { data: scope === undefined ? undefined : data, waiting: isLoading && settled !== scope }
}
