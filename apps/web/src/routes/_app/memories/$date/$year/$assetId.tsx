import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { useEffect } from 'react'

import { ListViewer } from '@/components/viewer/list-viewer'
import { memoryAssetsQuery } from '@/lib/api/endpoints'
import { type MemoryOf, memoryOf } from '@/lib/memories'

export const Route = createFileRoute('/_app/memories/$date/$year/$assetId')({
  component: MemoryViewerPage,
})

function MemoryViewerPage() {
  const { date, year, assetId } = Route.useParams()
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const memory = memoryOf(date, year, scope)
  return memory && <MemoryViewer memory={memory} assetId={assetId} />
}

/** The viewer over a memory, stepping through its photos and videos. */
function MemoryViewer({ memory, assetId }: { memory: MemoryOf; assetId: string }) {
  const params = Route.useParams()
  const search = Route.useSearch()
  const navigate = useNavigate()
  const query = useInfiniteQuery(memoryAssetsQuery(memory))
  const assets = query.data?.pages.flatMap((page) => page.assets) ?? []

  // An address can name an asset further down than the first page; its neighbours are known once it is loaded.
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = query
  const unlisted = query.isSuccess && !assets.some((asset) => asset.id === assetId)
  const wanted = unlisted && hasNextPage && !isFetchingNextPage && !isFetchNextPageError ? assets.length : undefined
  useEffect(() => {
    if (wanted !== undefined) void fetchNextPage()
  }, [wanted, fetchNextPage])

  return (
    <ListViewer
      assetId={assetId}
      assets={assets}
      pages={query}
      timeline={{ view: 'library', scope: memory.scope }}
      place={{ memory }}
      onShow={(id, state) =>
        void navigate({
          to: '/memories/$date/$year/$assetId',
          params: { ...params, assetId: id },
          search,
          state,
          replace: true,
          resetScroll: false,
        })
      }
      onLeave={() => void navigate({ to: '/memories/$date/$year', params, search, resetScroll: false })}
    />
  )
}
