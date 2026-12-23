import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'

import { ListViewer } from '@/components/viewer/list-viewer'
import { searchQuery } from '@/lib/api/endpoints'
import { timelineOfSearch } from '@/lib/search'

export const Route = createFileRoute('/_app/search/$assetId')({
  component: SearchViewer,
})

/** The viewer over the results of a search, stepping through them from the best match. */
function SearchViewer() {
  const { assetId } = Route.useParams()
  const search = Route.useSearch()
  const navigate = useNavigate()
  const results = useInfiniteQuery(searchQuery(search))
  return (
    <ListViewer
      assetId={assetId}
      assets={results.data?.pages.flatMap((page) => page.assets) ?? []}
      pages={results}
      timeline={timelineOfSearch(search)}
      find={search.q}
      place={{ search }}
      onShow={(id, state) =>
        void navigate({
          to: '/search/$assetId',
          params: { assetId: id },
          search,
          state,
          replace: true,
          resetScroll: false,
        })
      }
      onLeave={() => void navigate({ to: '/search', search, resetScroll: false })}
    />
  )
}
