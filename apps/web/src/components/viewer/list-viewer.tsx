import { useQuery } from '@tanstack/react-query'
import { useLocation, useRouter } from '@tanstack/react-router'
import { useEffect } from 'react'

import type { AssetPages } from '@/components/grid/timeline-asset-grid'
import type { SlideshowOf } from '@/components/slideshow/slides'
import { assetQuery } from '@/lib/api/endpoints'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import type { TimelineOf } from '@/lib/timeline/views'

import { backToGrid } from './back-to-grid'
import { ViewerFrame } from './viewer-frame'

/** The viewer over a `TimelineAssetGrid`, stepping through its assets in their order and loading more at their end. */
export function ListViewer({
  assetId,
  assets,
  pages: { hasNextPage, isFetchingNextPage, fetchNextPage },
  timeline,
  find,
  place,
  onShow,
  onLeave,
}: {
  assetId: string
  assets: readonly TimelineAsset[]
  pages: AssetPages
  /** The timeline whose stacks the assets stand for. */
  timeline: TimelineOf
  /** What was searched for, to mark it in the text of the photos. */
  find?: string
  /** Where the grid's tiles open. */
  place: SlideshowOf
  /** Goes to another asset, with the state its address keeps. */
  onShow: (id: string, state: { fromTimeline: boolean }) => void
  /** Goes to the grid when the viewer was not opened from it. */
  onLeave: () => void
}) {
  const router = useRouter()
  const fromTimeline = useLocation({ select: (location) => location.state.fromTimeline === true })
  const asset = useQuery(assetQuery(assetId))
  // An asset of a stack, reached through the stack's strip, is placed where the one its stack is shown as is.
  const stackId = asset.data?.stackId ?? assets.find((entry) => entry.id === assetId)?.stack?.id
  const index = assets.findIndex(
    (entry) => entry.id === assetId || (stackId !== undefined && entry.stack?.id === stackId),
  )
  const listed = assets[index]

  const atEnd = index >= 0 && index === assets.length - 1
  useEffect(() => {
    if (atEnd && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [atEnd, hasNextPage, isFetchingNextPage, fetchNextPage])

  return (
    <ViewerFrame
      assetId={assetId}
      gridId={listed?.id}
      place={place}
      current={listed?.id === assetId ? listed : undefined}
      stack={listed?.stack && listed.stack.size > 1 ? { timeline, id: listed.stack.id } : undefined}
      previous={index > 0 ? assets[index - 1] : undefined}
      next={index >= 0 ? assets[index + 1] : undefined}
      find={find}
      leaveAfter={timeline.scope === 'all' ? ['trashed', 'archived'] : ['trashed', 'archived', 'moved']}
      onShow={(id) => onShow(id, { fromTimeline })}
      onClose={() => {
        if (fromTimeline) backToGrid(router)
        else onLeave()
      }}
    />
  )
}
