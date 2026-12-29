import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { useEffect, useMemo, useState } from 'react'

import { useAlbumCover } from '@/components/albums/use-album-cover'
import { blockedStarKeys } from '@/components/labels/use-star-keys'
import { MediaUrlsContext } from '@/components/media-urls'
import { SharedViewer } from '@/components/viewer/shared-viewer'
import { ViewerFrame } from '@/components/viewer/viewer-frame'
import { useAlbums } from '@/hooks/use-albums'
import { useAlbumOrder } from '@/hooks/use-orders'
import { pictureOf } from '@/lib/albums'
import { albumItemsQuery, albumMediaUrls, albumOriginalUrl } from '@/lib/api/endpoints'
import type { AlbumItem } from '@/lib/api/schema.gen'
import { tileOf } from '@/lib/assets'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/albums/$albumId/$assetId')({
  component: AlbumViewer,
})

/**
 * The viewer over an album, stepping through it in the album's order: with all that can be done to an asset of the
 * user's libraries, and the reduced one for what they see through the album alone.
 */
function AlbumViewer() {
  const { albumId, assetId } = Route.useParams()
  const navigate = useNavigate()
  const router = useRouter()
  const fromGrid = useLocation({ select: (location) => location.state.fromTimeline === true })
  const album = useAlbums().data?.find((entry) => entry.id === albumId)
  const coverOf = useAlbumCover(album)
  const [order] = useAlbumOrder(albumId)
  const pages = useInfiniteQuery(albumItemsQuery(albumId, order))
  const urls = useMemo(() => albumMediaUrls(albumId), [albumId])
  const list = pages.data?.pages.flatMap((page) => page.items) ?? []
  const index = list.findIndex((item) => pictureOf(item).id === assetId)
  const current = list[index]
  const asset = current?.asset

  // An asset that leaves the album keeps the viewer it is shown in, which then moves on by itself.
  const [known, setKnown] = useState<{ assetId: string; source: AlbumItem['asset']['source'] }>()
  if (asset && (known?.assetId !== assetId || known.source !== asset.source)) {
    setKnown({ assetId, source: asset.source })
  }
  // Until an asset is listed, only an album without others in it tells that it is in the user's library.
  const source = asset?.source ?? (known?.assetId === assetId ? known.source : undefined)
  const inLibrary = source === undefined ? album?.memberCount === 0 : source === 'library'

  const { hasNextPage, isFetchingNextPage, fetchNextPage } = pages
  const wantsMore = index >= 0 ? index === list.length - 1 : source === undefined && album !== undefined && !inLibrary
  useEffect(() => {
    if (wantsMore && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [wantsMore, hasNextPage, isFetchingNextPage, fetchNextPage])

  const before = index > 0 ? list[index - 1] : undefined
  const after = index >= 0 ? list[index + 1] : undefined
  const viewer = {
    assetId,
    place: { albumId },
    previous: before && pictureOf(before),
    next: after && pictureOf(after),
    onShow: (id: string) =>
      void navigate({
        to: '/albums/$albumId/$assetId',
        params: { albumId, assetId: id },
        state: { fromTimeline: fromGrid },
        replace: true,
        resetScroll: false,
      }),
    onClose: () => {
      if (fromGrid) router.history.back()
      else void navigate({ to: '/albums/$albumId', params: { albumId }, resetScroll: false })
    },
  }

  if (!album && source === undefined) return null
  if (inLibrary) {
    return (
      <ViewerFrame
        {...viewer}
        current={asset?.source === 'library' ? tileOf(asset) : undefined}
        leaveAfter={['trashed', 'hidden']}
        here={coverOf(assetId)}
      />
    )
  }
  const shared = asset?.source === 'album' ? asset : undefined
  return (
    <MediaUrlsContext value={urls}>
      <SharedViewer
        {...viewer}
        asset={shared?.picture}
        download={
          shared?.canDownload ? { url: albumOriginalUrl(albumId, assetId), label: m.viewer_download() } : undefined
        }
        addedBy={current?.addedBy.name}
        keys={blockedStarKeys(m.stars_not_own())}
      />
    </MediaUrlsContext>
  )
}
