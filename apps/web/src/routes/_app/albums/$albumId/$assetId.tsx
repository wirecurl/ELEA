import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { useEffect } from 'react'

import { ViewerFrame } from '@/components/viewer/viewer-frame'
import { albumAssetsQuery } from '@/lib/api/endpoints'
import { tileOf } from '@/lib/assets'

export const Route = createFileRoute('/_app/albums/$albumId/$assetId')({
  component: AlbumViewer,
})

/** The viewer over an album, stepping through it in the album's order. */
function AlbumViewer() {
  const { albumId, assetId } = Route.useParams()
  const navigate = useNavigate()
  const router = useRouter()
  const fromGrid = useLocation({ select: (location) => location.state.fromTimeline === true })
  const assets = useInfiniteQuery(albumAssetsQuery(albumId))
  const list = assets.data?.pages.flatMap((page) => page.assets) ?? []
  const index = list.findIndex((asset) => asset.id === assetId)
  const current = list[index]

  const atEnd = index >= 0 && index === list.length - 1
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = assets
  useEffect(() => {
    if (atEnd && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [atEnd, hasNextPage, isFetchingNextPage, fetchNextPage])

  return (
    <ViewerFrame
      assetId={assetId}
      current={current && tileOf(current)}
      previous={index > 0 ? list[index - 1]?.id : undefined}
      next={index >= 0 ? list[index + 1]?.id : undefined}
      leaveAfter={['trashed']}
      onShow={(id) =>
        void navigate({
          to: '/albums/$albumId/$assetId',
          params: { albumId, assetId: id },
          state: { fromTimeline: fromGrid },
          replace: true,
          resetScroll: false,
        })
      }
      onClose={() => {
        if (fromGrid) router.history.back()
        else void navigate({ to: '/albums/$albumId', params: { albumId }, resetScroll: false })
      }}
    />
  )
}
