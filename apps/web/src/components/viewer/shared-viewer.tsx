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
 * A photo or video somebody sees through an album link or a shared album alone: its neighbours a key away, a download
 * when that is allowed, and nothing about the asset beyond when it was taken and who added it.
 */
export function SharedViewer({
  assetId,
  asset,
  previous,
  next,
  download,
  addedBy,
  onShow,
  onClose,
}: {
  assetId: string
  /** Absent while the album loads, and once the asset has left it. */
  asset: PublicAsset | undefined
  previous?: Neighbour
  next?: Neighbour
  /** The address of the original, when it may be downloaded. */
  download?: string
  /** Who added it to the album; a visitor of a link is not told. */
  addedBy?: string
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
        (live || asset?.capturedLocal || addedBy) && (
          <>
            {live && <LiveBadge live={live} />}
            {(asset?.capturedLocal || addedBy) && (
              <div
                className={`${GLASS} flex min-h-10 min-w-0 flex-col justify-center rounded-3xl px-4 py-1 text-sm sm:flex-row sm:items-center sm:gap-3`}
              >
                {asset?.capturedLocal && <p className="truncate">{formatWallClock(asset.capturedLocal)}</p>}
                {addedBy && (
                  <p className="truncate max-sm:text-xs sm:text-muted-foreground">
                    {m.album_added_by({ name: addedBy })}
                  </p>
                )}
              </div>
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
