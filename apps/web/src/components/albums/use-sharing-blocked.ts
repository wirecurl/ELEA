import { useQuery } from '@tanstack/react-query'

import { leavesOut } from '@/lib/album-rules'
import { albumCriteriaQuery } from '@/lib/api/endpoints'
import type { Album } from '@/lib/api/schema.gen'

/** Whether the criteria of the user's album keep it from being shared; never for one filled by hand. */
export function useSharingBlocked({ id, smart }: Album): boolean {
  const criteria = useQuery({ ...albumCriteriaQuery(id), enabled: smart })
  return criteria.data !== undefined && leavesOut(criteria.data.rule)
}
