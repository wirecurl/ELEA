import { cn } from 'cn'
import { DownloadIcon } from 'lucide-react'

import { useMediaUrls } from '@/components/media-urls'
import { buttonVariants } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { PublicAsset } from '@/lib/api/schema.gen'
import { formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { LiveBadge, Media } from './media'
import { Stage } from './stage'
import { type Neighbour, ViewerSurface } from './surface'
import { GLASS, TOOLBAR_BUTTON } from './toolbar-button'
import { useLivePhoto } from './use-live-photo'

/**
 * A photo or video of an album link for a visitor: its neighbours a key away, a download when the link allows one,
 * and nothing about the asset beyond when it was taken.
 */
export function LinkViewer({
  assetId,
  asset,
  previous,
  next,
  download,
  onShow,
  onClose,
}: {
  assetId: string
  /** Absent while the album loads, and once the asset has left it. */
  asset: PublicAsset | undefined
  previous?: Neighbour
  next?: Neighbour
  /** The address of the original, when the link allows downloads. */
  download?: string
  onShow: (id: string) => void
  onClose: () => void
}) {
  const urls = useMediaUrls()
  const live = useLivePhoto(assetId, asset?.livePhoto ?? false)

  const kind = asset?.kind === 'video' ? m.tile_video() : m.tile_photo()
  const label = asset?.capturedLocal ? m.viewer_title_dated({ kind, date: formatWallClock(asset.capturedLocal) }) : kind
  const ground = (asset?.thumbhash && thumbhashUrl(asset.thumbhash)) || urls.thumbnail(assetId)

  return (
    <ViewerSurface
      label={label}
      assetId={assetId}
      aspect={asset?.width && asset.height ? asset.width / asset.height : undefined}
      zoomable={asset?.kind === 'image'}
      mediaControls={asset?.kind === 'video'}
      tileId={assetId}
      ground={ground}
      previous={previous}
      next={next}
      onShow={onShow}
      onClose={onClose}
      badges={
        (live || asset?.capturedLocal) && (
          <>
            {live && <LiveBadge live={live} />}
            {asset?.capturedLocal && (
              <p className={`${GLASS} flex h-10 min-w-0 items-center rounded-full px-4 text-sm`}>
                <span className="truncate">{formatWallClock(asset.capturedLocal)}</span>
              </p>
            )}
          </>
        )
      }
      actions={
        download !== undefined &&
        asset && (
          <Tooltip>
            <TooltipTrigger
              render={
                <a
                  href={download}
                  download
                  aria-label={m.viewer_download()}
                  className={cn(buttonVariants({ variant: 'ghost', size: 'icon-lg' }), TOOLBAR_BUTTON, GLASS)}
                />
              }
            >
              <DownloadIcon />
            </TooltipTrigger>
            <TooltipContent>{m.viewer_download()}</TooltipContent>
          </Tooltip>
        )
      }
    >
      <Media
        key={assetId}
        assetId={assetId}
        version={asset?.thumbhash}
        kind={asset?.kind}
        live={live}
        still={<Stage assetId={assetId} version={asset?.thumbhash} />}
      />
    </ViewerSurface>
  )
}
