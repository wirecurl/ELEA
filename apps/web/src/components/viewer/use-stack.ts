import { useQuery } from '@tanstack/react-query'

import { timelineStackQuery } from '@/lib/api/endpoints'
import type { TimelineOf } from '@/lib/timeline/views'

/** A stack as a timeline shows it. */
export interface StackOf {
  timeline: TimelineOf
  id: string
}

/** The stack's assets with the one shown and those beside it in the stack. */
export function useStack(stack: StackOf | undefined, assetId: string) {
  const query = useQuery({
    ...timelineStackQuery(stack?.timeline ?? { view: 'library', scope: 'all' }, stack?.id ?? ''),
    enabled: stack !== undefined,
  })
  const assets = query.data?.assets ?? []
  const index = assets.findIndex((asset) => asset.id === assetId)
  return {
    data: query.data,
    current: assets[index],
    previous: index > 0 ? assets[index - 1]?.id : undefined,
    next: index >= 0 ? assets[index + 1]?.id : undefined,
  }
}
