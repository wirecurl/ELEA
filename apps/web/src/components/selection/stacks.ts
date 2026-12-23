import type { QueryClient } from '@tanstack/react-query'

import { timelineStackQuery } from '@/lib/api/endpoints'
import type { Dated } from '@/lib/capture-time'
import type { TimelineOf } from '@/lib/timeline/views'

import type { ActionAsset } from './asset-actions'

/** Whether an asset stands for more than itself in a timeline. */
export const standsForStack = (asset: ActionAsset): boolean => asset.stack != null && asset.stack.size > 1

/** The assets with every asset of the stacks they stand for, as the timeline shows them now. */
export async function withStacks(
  queryClient: QueryClient,
  timeline: TimelineOf,
  assets: readonly ActionAsset[],
): Promise<Dated[]> {
  const expanded = await Promise.all(
    assets.map(async (asset) =>
      asset.stack && standsForStack(asset)
        ? (await queryClient.fetchQuery(timelineStackQuery(timeline, asset.stack.id))).assets
        : [asset],
    ),
  )
  return [...new Map(expanded.flat().map((asset) => [asset.id, asset])).values()]
}
