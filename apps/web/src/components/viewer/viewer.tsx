import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate, useRouter } from '@tanstack/react-router'

import { assetQuery, timelineBucketsQuery, timelineMonthQuery } from '@/lib/api/endpoints'
import type { TimelineAsset, TimelineScope, TimelineView } from '@/lib/api/schema.gen'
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
  const cachedMonth = queryClient
    .getQueriesData<TimelineAsset[]>({ queryKey: ['timeline', view, scope, 'month'] })
    .find(([, assets]) => assets?.some((entry) => entry.id === assetId))?.[0][4]
  const month = typeof cachedMonth === 'string' ? cachedMonth : asset.data && monthOf(asset.data)
  const monthAssets = useQuery(monthQuery(view, scope, month))
  const around =
    month && buckets.data
      ? neighbours(
          buckets.data,
          (key) => queryClient.getQueryData(timelineMonthQuery(view, scope, key).queryKey),
          month,
          assetId,
        )
      : {}
  const index = monthAssets.data?.findIndex((entry) => entry.id === assetId) ?? -1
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
      current={around.current}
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
