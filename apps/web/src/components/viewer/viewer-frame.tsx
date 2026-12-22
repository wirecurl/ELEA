import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import { ChevronLeftIcon, ChevronRightIcon, DownloadIcon, InfoIcon, XIcon } from 'lucide-react'
import { type KeyboardEvent, useContext, useEffect, useRef, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { MediaBadge } from '@/components/media-badge'
import { useMediaUrls } from '@/components/media-urls'
import { type AssetActionsHandle, type AssetChange, AssetActions } from '@/components/selection/asset-actions'
import { RevealContext } from '@/components/timeline/reveal'
import { Button, buttonVariants } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { isApiError } from '@/lib/api/client'
import { assetQuery, originalUrl } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Asset, TimelineAsset } from '@/lib/api/schema.gen'
import { formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { DisplaySwitch } from './display-switch'
import { InfoPanel } from './info-panel'
import { Media } from './media'
import { isLivePhoto, resourceName } from './resource'
import { Stage } from './stage'
import { TOOLBAR_BUTTON, ToolbarButton } from './toolbar-button'
import { StackStrip } from './stack-strip'
import { type StackOf, useStack } from './use-stack'

const actionAsset = (asset: Asset) => ({
  id: asset.id,
  libraryId: asset.libraryId,
  contributorId: asset.contributor.id,
  favourite: asset.favourite,
  archived: asset.archived,
})

/**
 * A photo or video as large as the window, over a blurred ground in its colours, with its neighbours in the grid
 * under it a key away. Once it closes, that grid brings the last asset shown into view.
 */
export function ViewerFrame({
  assetId,
  gridId = assetId,
  current,
  stack,
  previous,
  next,
  leaveAfter,
  onShow,
  onClose,
}: {
  assetId: string
  /** The asset the grid shows for it: itself, or the one its stack is shown as. */
  gridId?: string
  /** The asset as the grid lists it, shown until the asset itself has loaded. */
  current?: TimelineAsset
  /** The stack it is in, as the grid's view shows it, to step through its assets. */
  stack?: StackOf
  /** The ids of the assets before and after it; absent at the ends and while they load. */
  previous?: string
  next?: string
  /** Changes that take the asset out of the grid; after them the viewer moves on to a neighbour. */
  leaveAfter: readonly AssetChange[]
  onShow: (id: string) => void
  onClose: () => void
}) {
  const reveal = useContext(RevealContext)
  const [infoOpen, setInfoOpen] = useState(false)
  const popup = useRef<HTMLDivElement>(null)
  const asset = useQuery(assetQuery(assetId))
  const urls = useMediaUrls()
  const stacked = useStack(stack, assetId)
  const listed = current ?? stacked.current

  const shownId = useRef(gridId)
  useEffect(() => {
    shownId.current = gridId
  }, [gridId])
  useEffect(() => () => reveal({ id: shownId.current }), [reveal])

  useEffect(() => {
    for (const neighbour of [previous, next]) {
      if (neighbour) new Image().src = urls.preview(neighbour)
    }
  }, [previous, next, urls])

  const show = (target: string | undefined) => {
    if (target) onShow(target)
  }

  // The neighbours while the asset was in the grid: an archived asset leaves it before the change is confirmed.
  const placed = useRef({ previous, next })
  useEffect(() => {
    if (listed) placed.current = { previous, next }
  })
  const leave = () => {
    const target = stacked.next ?? stacked.previous ?? placed.current.next ?? placed.current.previous
    if (target) onShow(target)
    else onClose()
  }
  const actions = useRef<AssetActionsHandle>(null)

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    // A focused video takes the arrow keys and space for itself.
    if (event.target instanceof HTMLMediaElement) return
    // Keys in an open menu or a field belong to it, and the stack's strip moves between its assets.
    if (event.target instanceof Element && event.target.closest('[role="menu"], input, textarea')) return
    if (event.target instanceof Element && event.target.closest('[data-stack-strip]') && STRIP_KEYS.has(event.key))
      return
    if (event.key === 'ArrowLeft') show(previous)
    else if (event.key === 'ArrowRight') show(next)
    else if (event.key === 'i') setInfoOpen((open) => !open)
    else if (event.key === 'f') actions.current?.toggleFavourite()
    else if (event.key === 'Delete') actions.current?.askTrash()
    else return
    event.preventDefault()
  }

  const ground = (listed?.thumbhash && thumbhashUrl(listed.thumbhash)) || urls.thumbnail(assetId)
  const kind = (asset.data?.kind ?? listed?.kind) === 'video' ? m.tile_video() : m.tile_photo()
  const label = asset.data?.capture
    ? m.viewer_title_dated({ kind, date: formatWallClock(asset.data.capture.local) })
    : kind

  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          ref={popup}
          aria-label={label}
          // On the popup itself, the arrow keys and Escape work at once; a focused button would show its tooltip first.
          initialFocus={popup}
          finalFocus={false}
          onKeyDown={onKeyDown}
          className="fixed inset-0 z-50 flex flex-col overflow-hidden bg-background text-foreground outline-none md:flex-row"
        >
          <div aria-hidden className="absolute inset-0 overflow-hidden">
            <div
              className="absolute -inset-16 scale-110 bg-cover bg-center blur-3xl saturate-150"
              style={{ backgroundImage: `url(${ground})` }}
            />
            <div className="absolute inset-0 bg-background/65" />
          </div>
          <DialogPrimitive.Title className="sr-only">{label}</DialogPrimitive.Title>
          <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
            <div className="flex items-center gap-1 p-2 sm:p-3">
              <ToolbarButton label={m.ui_close()} onClick={onClose}>
                <XIcon />
              </ToolbarButton>
              <div className="flex-1" />
              {asset.data && (
                <div className="flex items-center gap-0.5 sm:gap-1">
                  <AssetActions
                    ref={actions}
                    assets={[actionAsset(asset.data)]}
                    onDone={(change) => leaveAfter.includes(change) && leave()}
                    buttonClassName={cn(TOOLBAR_BUTTON, 'max-sm:size-9')}
                  />
                  <DisplaySwitch asset={asset.data} className={cn(TOOLBAR_BUTTON, 'max-sm:size-9')} />
                  <Download asset={asset.data} />
                </div>
              )}
              <ToolbarButton
                label={m.viewer_info()}
                shortcut={{ key: 'I', hint: 'I' }}
                pressed={infoOpen}
                onClick={() => setInfoOpen((open) => !open)}
              >
                <InfoIcon />
              </ToolbarButton>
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
              {asset.isError ? (
                <div className="mx-auto w-full max-w-md">
                  {isApiError(asset.error, 'asset_not_found') ? (
                    <p className="text-center text-muted-foreground">{errorMessage(asset.error)}</p>
                  ) : (
                    <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
                  )}
                </div>
              ) : (
                <Media
                  key={assetId}
                  assetId={assetId}
                  kind={asset.data?.kind ?? listed?.kind}
                  live={isLivePhoto(asset.data)}
                  still={<Stage assetId={assetId} />}
                />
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
              <div className="pointer-events-none absolute right-4 bottom-4 flex gap-1 sm:right-6 sm:bottom-6">
                {(listed?.raw ?? asset.data?.resources.some((resource) => resource.cameraRaw)) && (
                  <MediaBadge>{m.tile_raw()}</MediaBadge>
                )}
              </div>
            </div>
            {stacked.data && stacked.data.assets.length > 1 && (
              <StackStrip stack={stacked.data} assetId={assetId} onShow={onShow} />
            )}
          </div>
          {infoOpen && (
            <InfoPanel
              asset={asset.data}
              onClose={() => setInfoOpen(false)}
              className="relative max-h-[55%] shrink-0 rounded-t-2xl border-t md:max-h-none md:w-80 md:rounded-none md:border-t-0 md:border-l lg:w-96"
            />
          )}
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

/** The keys the stack's strip takes for itself. */
const STRIP_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'Enter', ' '])

/** Downloads an original: directly when the asset has one file, from a menu when it has several. */
function Download({ asset }: { asset: Asset }) {
  const [only] = asset.resources
  if (asset.resources.length === 1 && only) {
    return (
      <Tooltip>
        <TooltipTrigger
          render={
            <a
              href={originalUrl(asset.id, only.id)}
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
    )
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon-lg" aria-label={m.viewer_download()} className={TOOLBAR_BUTTON} />}
      >
        <DownloadIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        {asset.resources.map((resource) => (
          <DropdownMenuItem key={resource.id} render={<a href={originalUrl(asset.id, resource.id)} download />}>
            <DownloadIcon />
            <span className="truncate">{resourceName(resource)}</span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
