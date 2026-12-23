import type { InfiniteQueryObserverResult } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useCallback } from 'react'

import { AssetMenu } from '@/components/selection/asset-menu'
import { GridSelectionBar } from '@/components/selection/grid-selection-bar'
import type { SlideshowOf } from '@/components/slideshow/slides'
import type { RevealRequest } from '@/components/timeline/reveal'
import type { TileNote } from '@/components/timeline/tile'
import { tileLink } from '@/components/timeline/tile-link'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import type { TimelineOf } from '@/lib/timeline/views'

import { AssetGrid } from './asset-grid'

/** What a grid or viewer needs of the query that loads its assets in pages. */
export type AssetPages = Pick<InfiniteQueryObserverResult, 'hasNextPage' | 'isFetchingNextPage' | 'fetchNextPage'>

/** Assets as the timeline lists them but without its months, such as the results of a search, with all their actions. */
export function TimelineAssetGrid({
  assets,
  pages: { hasNextPage, isFetchingNextPage, fetchNextPage },
  open,
  timeline,
  note,
  reveal,
}: {
  assets: readonly TimelineAsset[]
  pages: AssetPages
  open: SlideshowOf
  /** The timeline whose stacks the assets stand for. */
  timeline: TimelineOf
  /** A line at the foot of a tile. */
  note?: (asset: TimelineAsset) => TileNote | undefined
  reveal?: RevealRequest
}) {
  const navigate = useNavigate()
  const more = useCallback(() => {
    if (!isFetchingNextPage) void fetchNextPage()
  }, [isFetchingNextPage, fetchNextPage])
  const byId = new Map(assets.map((asset) => [asset.id, asset]))
  const actionAssets = (ids: readonly string[]) =>
    ids.flatMap((id) => {
      const asset = byId.get(id)
      return asset ? [{ ...asset, archived: timeline.view === 'archive' }] : []
    })
  return (
    <AssetGrid
      assets={assets}
      open={open}
      hasMore={hasNextPage}
      onMore={more}
      note={note}
      reveal={reveal}
      selectionBar={(ids, clear) => (
        <GridSelectionBar assets={actionAssets(ids)} stacks={timeline} place={open} onClear={clear} />
      )}
      draggable
      menu={(target, clear) => (
        <AssetMenu
          target={target}
          assets={actionAssets(target.ids)}
          stacks={timeline}
          place={open}
          onOpen={() => void navigate(tileLink(open, target.id))}
          onClear={clear}
        />
      )}
    />
  )
}
