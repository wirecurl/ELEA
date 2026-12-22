import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate, useRouter } from '@tanstack/react-router'

import { assetQuery, timelineBucketsQuery, timelineMonthQuery } from '@/lib/api/endpoints'
import type { StackAssets, TimelineAsset, TimelineScope, TimelineView } from '@/lib/api/schema.gen'
import { monthOf, neighbours } from '@/lib/timeline/neighbours'
import { searchOf, VIEW_ROUTES } from '@/lib/timeline/views'

import { ViewerFrame } from './viewer-frame'

/** The month query, waiting while the month is not known. */
const monthQuery = (view: TimelineView, scope: TimelineScope, month: string | undefined) => ({
  ...timelineMonthQuery(view, scope, month ?? ''),
  enabled: month !== undefined,
})

/** The viewer over a timeline view, stepping through it in the timeline's order across months. */
export function Viewer({ view, assetId, scope }: { view: TimelineView; assetId: string; scope: TimelineScope }) {
  const navigate = useNavigate()
  const router = useRouter()
  const queryClient = useQueryClient()
  const fromTimeline = useLocation({ select: (location) => location.state.fromTimeline === true })
  const search = searchOf(scope)

  const asset = useQuery(assetQuery(assetId))
  const buckets = useQuery(timelineBucketsQuery(view, scope))
  const months = queryClient.getQueriesData<TimelineAsset[]>({ queryKey: ['timeline', view, scope, 'month'] })
  // Known from the grid or the stack's strip before the asset itself has loaded, so the strip stays while it does.
  const stackId = asset.data
    ? (asset.data.stackId ?? undefined)
    : (months.flatMap(([, assets]) => assets ?? []).find((entry) => entry.id === assetId)?.stack?.id ??
      queryClient
        .getQueriesData<StackAssets>({ queryKey: ['timeline', view, scope, 'stack'] })
        .find(([, stack]) => stack?.assets.some((entry) => entry.id === assetId))?.[1]?.id)
  // An asset of a stack that the timeline shows as another is placed where that one is.
  const placedAs = (entry: TimelineAsset) =>
    entry.id === assetId || (stackId !== undefined && entry.stack?.id === stackId)
  const cached =
    months.find(([, assets]) => assets?.some((entry) => entry.id === assetId)) ??
    months.find(([, assets]) => assets?.some(placedAs))
  const cachedMonth = cached?.[0][4]
  const month = typeof cachedMonth === 'string' ? cachedMonth : asset.data && monthOf(asset.data)
  const monthAssets = useQuery(monthQuery(view, scope, month))
  const gridId = (monthAssets.data?.find((entry) => entry.id === assetId) ?? monthAssets.data?.find(placedAs))?.id
  const around =
    month && buckets.data && gridId
      ? neighbours(
          buckets.data,
          (key) => queryClient.getQueryData(timelineMonthQuery(view, scope, key).queryKey),
          month,
          gridId,
        )
      : {}
  const index = gridId === undefined ? -1 : (monthAssets.data?.findIndex((entry) => entry.id === gridId) ?? -1)
  useQuery(monthQuery(view, scope, index === 0 ? around.newerMonth : undefined))
  useQuery(
    monthQuery(
      view,
      scope,
      index >= 0 && index === (monthAssets.data?.length ?? 0) - 1 ? around.olderMonth : undefined,
    ),
  )

  return (
    <ViewerFrame
      assetId={assetId}
      gridId={gridId}
      current={around.current?.id === assetId ? around.current : undefined}
      stack={stackId === undefined ? undefined : { view, scope, id: stackId }}
      previous={around.previous?.id}
      next={around.next?.id}
      leaveAfter={scope === 'all' ? ['trashed', 'archived'] : ['trashed', 'archived', 'moved']}
      onShow={(id) =>
        void navigate({
          to: VIEW_ROUTES[view].asset,
          params: { assetId: id },
          search,
          state: { fromTimeline },
          replace: true,
          resetScroll: false,
        })
      }
      onClose={() => {
        if (fromTimeline) router.history.back()
        else void navigate({ to: VIEW_ROUTES[view].list, search, resetScroll: false })
      }}
    />
  )
}
