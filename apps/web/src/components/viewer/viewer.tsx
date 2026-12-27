import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { useMemo } from 'react'

import { timelineAssetLink, timelineLink } from '@/components/timeline/tile-link'
import {
  assetQuery,
  timelineBucketsQuery,
  timelineKey,
  timelinePartQuery,
  timelinePositionQuery,
} from '@/lib/api/endpoints'
import type { StackAssets, TimelineAsset } from '@/lib/api/schema.gen'
import { contentOf } from '@/lib/collections'
import { monthOf, neighbours } from '@/lib/timeline/neighbours'
import { type MonthPart, PART_SIZE, partsOf } from '@/lib/timeline/parts'
import { placedBy, type TimelineOf } from '@/lib/timeline/views'

import { backToGrid } from './back-to-grid'
import { ViewerFrame } from './viewer-frame'

/** The query of a part of a month, waiting while the part is not known. */
const partQuery = (of: TimelineOf, part: MonthPart | undefined) => ({
  ...timelinePartQuery(of, part ?? { month: '', index: 0 }),
  enabled: part !== undefined,
})

/** The viewer over a timeline, stepping through it in the timeline's order across months. */
export function Viewer({ of, assetId }: { of: TimelineOf; assetId: string }) {
  const navigate = useNavigate()
  const router = useRouter()
  const queryClient = useQueryClient()
  const content = contentOf(of.collection)
  const fromTimeline = useLocation({ select: (location) => location.state.fromTimeline === true })

  const asset = useQuery(assetQuery(assetId))
  const buckets = useQuery(timelineBucketsQuery(of))
  const parts = useMemo(() => buckets.data?.flatMap(partsOf) ?? [], [buckets.data])
  const loaded = queryClient.getQueriesData<TimelineAsset[]>({ queryKey: [...timelineKey(of), 'month'] })
  // Known from the grid or the stack's strip before the asset itself has loaded, so the strip stays while it does.
  const stackId = asset.data
    ? (asset.data.stackId ?? undefined)
    : (loaded.flatMap(([, assets]) => assets ?? []).find((entry) => entry.id === assetId)?.stack?.id ??
      queryClient
        .getQueriesData<StackAssets>({ queryKey: [...timelineKey(of), 'stack'] })
        .find(([, stack]) => stack?.assets.some((entry) => entry.id === assetId))?.[1]?.id)
  // An asset of a stack that the timeline shows as another is placed where that one is.
  const placedAs = (entry: TimelineAsset) =>
    entry.id === assetId || (stackId !== undefined && entry.stack?.id === stackId)
  const cached =
    loaded.find(([, assets]) => assets?.some((entry) => entry.id === assetId)) ??
    loaded.find(([, assets]) => assets?.some(placedAs))
  const partAt = (month: unknown, index: unknown) =>
    parts.find((entry) => entry.month === month && entry.index === index)
  const [cachedMonth, cachedIndex] = cached?.[0].slice(-2) ?? []
  const known = partAt(cachedMonth, cachedIndex)
  const month = asset.data && monthOf(asset.data, of)
  // Only the server knows where in a large month an asset is that no grid has loaded.
  const asksServer = placedBy(of) === 'edited' || partAt(month, 1) !== undefined
  const position = useQuery({
    ...timelinePositionQuery(of, assetId),
    enabled: buckets.isSuccess && known === undefined && asksServer,
  })
  const part =
    known ??
    (position.data
      ? partAt(position.data.month, Math.floor(position.data.index / PART_SIZE))
      : asksServer
        ? undefined
        : partAt(month, 0))
  const assets = useQuery(partQuery(of, part)).data
  const gridId = (assets?.find((entry) => entry.id === assetId) ?? assets?.find(placedAs))?.id
  const around =
    part && gridId
      ? neighbours(parts, (entry) => queryClient.getQueryData(timelinePartQuery(of, entry).queryKey), part, gridId)
      : {}
  const index = gridId === undefined ? -1 : (assets?.findIndex((entry) => entry.id === gridId) ?? -1)
  useQuery(partQuery(of, index === 0 ? around.newer : undefined))
  useQuery(partQuery(of, index >= 0 && index === (assets?.length ?? 0) - 1 ? around.older : undefined))

  return (
    <ViewerFrame
      assetId={assetId}
      gridId={gridId}
      place={{ timeline: of }}
      current={around.current?.id === assetId ? around.current : undefined}
      stack={stackId === undefined ? undefined : { timeline: of, id: stackId }}
      previous={around.previous}
      next={around.next}
      leaveAfter={[
        'trashed',
        'archived',
        'hidden',
        ...(of.scope === 'all' ? [] : (['moved'] as const)),
        ...(content ? ([`no-${content}`] as const) : []),
      ]}
      onShow={(id) => {
        void navigate({
          ...timelineAssetLink(of, id),
          state: { fromTimeline },
          replace: true,
          resetScroll: false,
        })
      }}
      onClose={() => {
        if (fromTimeline) backToGrid(router)
        else void navigate({ ...timelineLink(of), resetScroll: false })
      }}
    />
  )
}
