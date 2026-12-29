import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { createFileRoute, useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { useEffect } from 'react'

import { SharedViewer } from '@/components/viewer/shared-viewer'
import { linkAlbumQuery, linkAssetsQuery, linkOriginalUrl } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/s/$token/$assetId')({
  component: LinkAssetViewer,
})

/** The viewer over an album link, stepping through the album in its order. */
function LinkAssetViewer() {
  const { token, assetId } = Route.useParams()
  const navigate = useNavigate()
  const router = useRouter()
  const fromGrid = useLocation({ select: (location) => location.state.fromTimeline === true })
  const album = useQuery(linkAlbumQuery(token))
  const assets = useInfiniteQuery({ ...linkAssetsQuery(token), enabled: album.isSuccess })
  const list = assets.data?.pages.flatMap((page) => page.assets) ?? []
  const index = list.findIndex((asset) => asset.id === assetId)

  const atEnd = index >= 0 && index === list.length - 1
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = assets
  useEffect(() => {
    if (atEnd && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [atEnd, hasNextPage, isFetchingNextPage, fetchNextPage])

  return (
    <SharedViewer
      assetId={assetId}
      place={{ linkToken: token }}
      asset={list[index]}
      previous={index > 0 ? list[index - 1] : undefined}
      next={index >= 0 ? list[index + 1] : undefined}
      download={
        album.data?.allowDownloads
          ? { url: linkOriginalUrl(token, assetId), label: m.viewer_download_menu() }
          : undefined
      }
      onShow={(id) =>
        void navigate({
          to: '/s/$token/$assetId',
          params: { token, assetId: id },
          state: { fromTimeline: fromGrid },
          replace: true,
          resetScroll: false,
        })
      }
      onClose={() => {
        if (fromGrid) router.history.back()
        else void navigate({ to: '/s/$token', params: { token }, resetScroll: false })
      }}
    />
  )
}
