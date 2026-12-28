import type { QueryClient } from '@tanstack/react-query'

import { timelineStackQuery } from '@/lib/api/endpoints'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import type { Dated } from '@/lib/capture-time'
import type { TimelineOf } from '@/lib/timeline/views'

import type { ActionAsset } from './action-asset'

/** Whether an asset stands for more than itself in a timeline. */
export const standsForStack = (asset: Pick<ActionAsset, 'stack'>): boolean =>
  asset.stack != null && asset.stack.size > 1

/** Browsers refuse requests when thousands wait, as those for all the stacks of a library would. */
const STACKS_AT_ONCE = 6

/** The assets with every asset of the stacks they stand for, as the timeline shows them now. */
export async function withStacks<A extends Dated & Pick<ActionAsset, 'stack'>>(
  queryClient: QueryClient,
  timeline: TimelineOf,
  assets: readonly A[],
): Promise<(A | TimelineAsset)[]> {
  const expanded: (A | TimelineAsset)[][] = []
  const waiting = [...assets.entries()].values()
  const expandNext = async () => {
    for (const [index, asset] of waiting) {
      expanded[index] =
        asset.stack && standsForStack(asset)
          ? (await queryClient.fetchQuery(timelineStackQuery(timeline, asset.stack.id))).assets
          : [asset]
    }
  }
  await Promise.all(Array.from({ length: STACKS_AT_ONCE }, expandNext))
  return [...new Map(expanded.flat().map((asset) => [asset.id, asset])).values()]
}
