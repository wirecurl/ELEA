import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { createFileRoute, useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { useEffect } from 'react'

import { ViewerFrame } from '@/components/viewer/viewer-frame'
import { assetQuery, searchQuery } from '@/lib/api/endpoints'
import { timelineOfSearch } from '@/lib/search'

export const Route = createFileRoute('/_app/search/$assetId')({
  component: SearchViewer,
})

/** The viewer over the results of a search, stepping through them from the best match. */
function SearchViewer() {
  const { assetId } = Route.useParams()
  const search = Route.useSearch()
  const navigate = useNavigate()
  const router = useRouter()
  const fromGrid = useLocation({ select: (location) => location.state.fromTimeline === true })
  const asset = useQuery(assetQuery(assetId))
  const results = useInfiniteQuery(searchQuery(search))
  const list = results.data?.pages.flatMap((page) => page.assets) ?? []
  // An asset of a stack, reached through the stack's strip, is placed where the stack's best match is.
  const stackId = asset.data?.stackId ?? list.find((entry) => entry.id === assetId)?.stack?.id
  const index = list.findIndex(
    (entry) => entry.id === assetId || (stackId !== undefined && stackId !== null && entry.stack?.id === stackId),
  )
  const listed = list[index]

  const atEnd = index >= 0 && index === list.length - 1
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = results
  useEffect(() => {
    if (atEnd && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [atEnd, hasNextPage, isFetchingNextPage, fetchNextPage])

  const timeline = timelineOfSearch(search)
  return (
    <ViewerFrame
      assetId={assetId}
      gridId={listed?.id}
      current={listed?.id === assetId ? listed : undefined}
      stack={listed?.stack && listed.stack.size > 1 ? { timeline, id: listed.stack.id } : undefined}
      previous={index > 0 ? list[index - 1]?.id : undefined}
      next={index >= 0 ? list[index + 1]?.id : undefined}
      leaveAfter={timeline.scope === 'all' ? ['trashed', 'archived'] : ['trashed', 'archived', 'moved']}
      onShow={(id) =>
        void navigate({
          to: '/search/$assetId',
          params: { assetId: id },
          search,
          state: { fromTimeline: fromGrid },
          replace: true,
          resetScroll: false,
        })
      }
      onClose={() => {
        if (fromGrid) router.history.back()
        else void navigate({ to: '/search', search, resetScroll: false })
      }}
    />
  )
}
