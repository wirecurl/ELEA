import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { cn } from 'cn'
import { ChevronLeftIcon, ChevronRightIcon, DownloadIcon, XIcon } from 'lucide-react'
import { type KeyboardEvent, useContext, useEffect, useRef } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { RevealContext } from '@/components/timeline/reveal'
import { buttonVariants } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { PublicAsset } from '@/lib/api/schema.gen'
import { formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { Media } from './media'
import { Stage } from './stage'
import { TOOLBAR_BUTTON, ToolbarButton } from './toolbar-button'

/**
 * A photo or video of an album link as large as the window, for a visitor: its neighbours a key away, a download
 * when the link allows one, and nothing about the asset beyond when it was taken.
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
  previous?: string
  next?: string
  /** The address of the original, when the link allows downloads. */
  download?: string
  onShow: (id: string) => void
  onClose: () => void
}) {
  const reveal = useContext(RevealContext)
  const urls = useMediaUrls()
  const popup = useRef<HTMLDivElement>(null)

  const shownId = useRef(assetId)
  useEffect(() => {
    shownId.current = assetId
  }, [assetId])
  useEffect(() => () => reveal({ id: shownId.current }), [reveal])

  useEffect(() => {
    for (const neighbour of [previous, next]) {
      if (neighbour) new Image().src = urls.preview(neighbour)
    }
  }, [previous, next, urls])

  const show = (target: string | undefined) => {
    if (target) onShow(target)
  }
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    // A focused video takes the arrow keys and space for itself.
    if (event.target instanceof HTMLMediaElement) return
    if (event.key === 'ArrowLeft') show(previous)
    else if (event.key === 'ArrowRight') show(next)
    else return
    event.preventDefault()
  }

  const kind = asset?.kind === 'video' ? m.tile_video() : m.tile_photo()
  const label = asset?.capturedLocal ? m.viewer_title_dated({ kind, date: formatWallClock(asset.capturedLocal) }) : kind
  const ground = (asset?.thumbhash && thumbhashUrl(asset.thumbhash)) || urls.thumbnail(assetId)

  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          ref={popup}
          aria-label={label}
          initialFocus={popup}
          finalFocus={false}
          onKeyDown={onKeyDown}
          className="fixed inset-0 z-50 flex flex-col overflow-hidden bg-background text-foreground outline-none"
        >
          <div aria-hidden className="absolute inset-0 overflow-hidden">
            <div
              className="absolute -inset-16 scale-110 bg-cover bg-center blur-3xl saturate-150"
              style={{ backgroundImage: `url(${ground})` }}
            />
            <div className="absolute inset-0 bg-background/65" />
          </div>
          <DialogPrimitive.Title className="sr-only">{label}</DialogPrimitive.Title>
          <div className="relative flex items-center gap-1 p-2 sm:p-3">
            <ToolbarButton label={m.ui_close()} onClick={onClose}>
              <XIcon />
            </ToolbarButton>
            <p className="min-w-0 flex-1 truncate px-2 text-sm text-muted-foreground">
              {asset?.capturedLocal && formatWallClock(asset.capturedLocal)}
            </p>
            {download !== undefined && asset && (
              <Tooltip>
                <TooltipTrigger
                  render={
                    <a
                      href={download}
                      download
                      aria-label={m.viewer_download()}
                      className={cn(buttonVariants({ variant: 'ghost', size: 'icon-lg' }), TOOLBAR_BUTTON)}
                    />
                  }
                >
                  <DownloadIcon />
                </TooltipTrigger>
                <TooltipContent>{m.viewer_download()}</TooltipContent>
              </Tooltip>
            )}
          </div>
          <div className="relative flex min-h-0 flex-1 items-center px-1 pb-2 sm:px-3 sm:pb-3">
            <ToolbarButton
              label={m.viewer_previous()}
              shortcut={{ key: 'ArrowLeft', hint: '←' }}
              disabled={!previous}
              onClick={() => show(previous)}
              className="absolute left-2 z-10 sm:left-3"
            >
              <ChevronLeftIcon />
            </ToolbarButton>
            {asset ? (
              <Media
                key={assetId}
                assetId={assetId}
                kind={asset.kind}
                live={asset.livePhoto}
                still={<Stage assetId={assetId} />}
              />
            ) : (
              <Stage key={assetId} assetId={assetId} />
            )}
            <ToolbarButton
              label={m.viewer_next()}
              shortcut={{ key: 'ArrowRight', hint: '→' }}
              disabled={!next}
              onClick={() => show(next)}
              className="absolute right-2 z-10 sm:right-3"
            >
              <ChevronRightIcon />
            </ToolbarButton>
          </div>
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}
