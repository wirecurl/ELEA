import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate, useRouter } from '@tanstack/react-router'

import { timelineAssetLink, timelineLink } from '@/components/timeline/tile-link'
import { assetQuery, timelineBucketsQuery, timelineKey, timelineMonthQuery } from '@/lib/api/endpoints'
import type { StackAssets, TimelineAsset } from '@/lib/api/schema.gen'
import { monthOf, neighbours } from '@/lib/timeline/neighbours'
import type { TimelineOf } from '@/lib/timeline/views'

import { backToGrid } from './back-to-grid'
import { ViewerFrame } from './viewer-frame'

/** The month query, waiting while the month is not known. */
const monthQuery = (of: TimelineOf, month: string | undefined) => ({
  ...timelineMonthQuery(of, month ?? ''),
  enabled: month !== undefined,
})

/** The viewer over a timeline, stepping through it in the timeline's order across months. */
export function Viewer({ of, assetId }: { of: TimelineOf; assetId: string }) {
  const navigate = useNavigate()
  const router = useRouter()
  const queryClient = useQueryClient()
  const fromTimeline = useLocation({ select: (location) => location.state.fromTimeline === true })

  const asset = useQuery(assetQuery(assetId))
  const buckets = useQuery(timelineBucketsQuery(of))
  const months = queryClient.getQueriesData<TimelineAsset[]>({ queryKey: [...timelineKey(of), 'month'] })
  // Known from the grid or the stack's strip before the asset itself has loaded, so the strip stays while it does.
  const stackId = asset.data
    ? (asset.data.stackId ?? undefined)
    : (months.flatMap(([, assets]) => assets ?? []).find((entry) => entry.id === assetId)?.stack?.id ??
      queryClient
        .getQueriesData<StackAssets>({ queryKey: [...timelineKey(of), 'stack'] })
        .find(([, stack]) => stack?.assets.some((entry) => entry.id === assetId))?.[1]?.id)
  // An asset of a stack that the timeline shows as another is placed where that one is.
  const placedAs = (entry: TimelineAsset) =>
    entry.id === assetId || (stackId !== undefined && entry.stack?.id === stackId)
  const cached =
    months.find(([, assets]) => assets?.some((entry) => entry.id === assetId)) ??
    months.find(([, assets]) => assets?.some(placedAs))
  const cachedMonth = cached?.[0].at(-1)
  const month = typeof cachedMonth === 'string' ? cachedMonth : asset.data && monthOf(asset.data, of.order)
  const monthAssets = useQuery(monthQuery(of, month))
  const gridId = (monthAssets.data?.find((entry) => entry.id === assetId) ?? monthAssets.data?.find(placedAs))?.id
  const around =
    month && buckets.data && gridId
      ? neighbours(buckets.data, (key) => queryClient.getQueryData(timelineMonthQuery(of, key).queryKey), month, gridId)
      : {}
  const index = gridId === undefined ? -1 : (monthAssets.data?.findIndex((entry) => entry.id === gridId) ?? -1)
  useQuery(monthQuery(of, index === 0 ? around.newerMonth : undefined))
  useQuery(monthQuery(of, index >= 0 && index === (monthAssets.data?.length ?? 0) - 1 ? around.olderMonth : undefined))

  return (
    <ViewerFrame
      assetId={assetId}
      gridId={gridId}
      place={{ timeline: of }}
      current={around.current?.id === assetId ? around.current : undefined}
      stack={stackId === undefined ? undefined : { timeline: of, id: stackId }}
      previous={around.previous}
      next={around.next}
      leaveAfter={of.scope === 'all' ? ['trashed', 'archived'] : ['trashed', 'archived', 'moved']}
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
