import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { cn } from 'cn'
import { ChevronLeftIcon, ChevronRightIcon, DownloadIcon, InfoIcon, XIcon } from 'lucide-react'
import { type KeyboardEvent, useContext, useEffect, useRef, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { MediaBadge } from '@/components/media-badge'
import { RevealContext } from '@/components/timeline/reveal'
import { Button, buttonVariants } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { isApiError } from '@/lib/api/client'
import {
  assetQuery,
  originalUrl,
  previewUrl,
  thumbnailUrl,
  timelineBucketsQuery,
  timelineMonthQuery,
} from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Asset, TimelineAsset, TimelineScope, TimelineView } from '@/lib/api/schema.gen'
import { formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { monthOf, neighbours } from '@/lib/timeline/neighbours'
import { searchOf, VIEW_ROUTES } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { InfoPanel } from './info-panel'
import { Media } from './media'
import { isLivePhoto, resourceName } from './resource'

/** The month query, waiting while the month is not known. */
const monthQuery = (view: TimelineView, scope: TimelineScope, month: string | undefined) => ({
  ...timelineMonthQuery(view, scope, month ?? ''),
  enabled: month !== undefined,
})

/** A photo or video as large as the window, over a blurred ground in its colours, with its neighbours a key away. */
export function Viewer({ view, assetId, scope }: { view: TimelineView; assetId: string; scope: TimelineScope }) {
  const navigate = useNavigate()
  const router = useRouter()
  const queryClient = useQueryClient()
  const fromTimeline = useLocation({ select: (location) => location.state.fromTimeline === true })
  const reveal = useContext(RevealContext)
  const [infoOpen, setInfoOpen] = useState(false)
  const popup = useRef<HTMLDivElement>(null)
  const search = searchOf(scope)

  const asset = useQuery(assetQuery(assetId))
  const buckets = useQuery(timelineBucketsQuery(view, scope))
  const cachedMonth = queryClient
    .getQueriesData<TimelineAsset[]>({ queryKey: ['timeline', view, scope, 'month'] })
    .find(([, assets]) => assets?.some((entry) => entry.id === assetId))?.[0][4]
  const month = typeof cachedMonth === 'string' ? cachedMonth : asset.data && monthOf(asset.data)
  const monthAssets = useQuery(monthQuery(view, scope, month))
  const around =
    month && buckets.data
      ? neighbours(
          buckets.data,
          (key) => queryClient.getQueryData(timelineMonthQuery(view, scope, key).queryKey),
          month,
          assetId,
        )
      : {}
  const index = monthAssets.data?.findIndex((entry) => entry.id === assetId) ?? -1
  useQuery(monthQuery(view, scope, index === 0 ? around.newerMonth : undefined))
  useQuery(
    monthQuery(
      view,
      scope,
      index >= 0 && index === (monthAssets.data?.length ?? 0) - 1 ? around.olderMonth : undefined,
    ),
  )

  const shownId = useRef(assetId)
  useEffect(() => {
    shownId.current = assetId
  }, [assetId])
  // The timeline under the viewer brings the last asset shown into view once the viewer closes.
  useEffect(() => () => reveal({ id: shownId.current }), [reveal])

  useEffect(() => {
    for (const neighbour of [around.previous, around.next]) {
      if (neighbour) new Image().src = previewUrl(neighbour.id)
    }
  }, [around.previous, around.next])

  const close = () => {
    if (fromTimeline) router.history.back()
    else void navigate({ to: VIEW_ROUTES[view].list, search, resetScroll: false })
  }
  const show = (target: TimelineAsset | undefined) => {
    if (!target) return
    void navigate({
      to: VIEW_ROUTES[view].asset,
      params: { assetId: target.id },
      search,
      state: { fromTimeline },
      replace: true,
      resetScroll: false,
    })
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    // A focused video takes the arrow keys and space for itself.
    if (event.target instanceof HTMLMediaElement) return
    // Keys in an open menu belong to the menu.
    if (event.target instanceof Element && event.target.closest('[role="menu"]')) return
    if (event.key === 'ArrowLeft') show(around.previous)
    else if (event.key === 'ArrowRight') show(around.next)
    else if (event.key === 'i') setInfoOpen((open) => !open)
    else return
    event.preventDefault()
  }

  const current = around.current
  const ground = (current?.thumbhash && thumbhashUrl(current.thumbhash)) || thumbnailUrl(assetId)
  const kind = (asset.data?.kind ?? current?.kind) === 'video' ? m.tile_video() : m.tile_photo()
  const label = asset.data?.capture
    ? m.viewer_title_dated({ kind, date: formatWallClock(asset.data.capture.local) })
    : kind

  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && close()}>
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
              <ToolbarButton label={m.ui_close()} onClick={close}>
                <XIcon />
              </ToolbarButton>
              <div className="flex-1" />
              {asset.data && <Download asset={asset.data} />}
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
                disabled={!around.previous}
                onClick={() => show(around.previous)}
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
                  kind={asset.data?.kind ?? current?.kind}
                  live={isLivePhoto(asset.data)}
                  still={<Stage assetId={assetId} />}
                />
              )}
              <ToolbarButton
                label={m.viewer_next()}
                shortcut={{ key: 'ArrowRight', hint: '→' }}
                disabled={!around.next}
                onClick={() => show(around.next)}
                className="absolute right-2 z-10 sm:right-3"
              >
                <ChevronRightIcon />
              </ToolbarButton>
              <div className="pointer-events-none absolute right-4 bottom-4 flex gap-1 sm:right-6 sm:bottom-6">
                {(current?.raw ?? asset.data?.resources.some((resource) => resource.cameraRaw)) && (
                  <MediaBadge>{m.tile_raw()}</MediaBadge>
                )}
              </div>
            </div>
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

/** The thumbnail at once, then the preview over it once it has loaded. */
function Stage({ assetId }: { assetId: string }) {
  const [thumbnail, setThumbnail] = useState<'loading' | 'loaded' | 'failed'>('loading')
  const [preview, setPreview] = useState<'loading' | 'loaded' | 'failed'>('loading')
  return (
    <div className="relative size-full">
      {thumbnail !== 'failed' && (
        <img
          src={thumbnailUrl(assetId)}
          alt=""
          draggable={false}
          onLoad={() => setThumbnail('loaded')}
          onError={() => setThumbnail('failed')}
          className="absolute inset-0 size-full object-contain"
        />
      )}
      {preview !== 'failed' && (
        <img
          src={previewUrl(assetId)}
          alt=""
          draggable={false}
          onLoad={() => setPreview('loaded')}
          onError={() => setPreview('failed')}
          className="absolute inset-0 size-full object-contain opacity-0 transition-opacity data-[loaded]:opacity-100"
          data-loaded={preview === 'loaded' ? '' : undefined}
        />
      )}
      {preview === 'loading' && thumbnail !== 'loaded' && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-6 text-muted-foreground" />
        </div>
      )}
      {preview === 'failed' && thumbnail === 'failed' && (
        <p className="absolute inset-0 flex items-center justify-center text-muted-foreground">
          {m.viewer_preview_unavailable()}
        </p>
      )}
    </div>
  )
}

const TOOLBAR_BUTTON = 'rounded-full bg-background/40 backdrop-blur-md'

function ToolbarButton({
  label,
  shortcut,
  pressed,
  className,
  children,
  ...props
}: {
  label: string
  /** The key as `aria-keyshortcuts` names it, and as the tooltip shows it. */
  shortcut?: { key: string; hint: string }
  pressed?: boolean
  disabled?: boolean
  onClick: () => void
  className?: string
  children: React.ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={label}
            aria-keyshortcuts={shortcut?.key}
            aria-pressed={pressed}
            className={cn(TOOLBAR_BUTTON, 'disabled:opacity-0', className)}
            {...props}
          />
        }
      >
        {children}
      </TooltipTrigger>
      <TooltipContent>{shortcut ? `${label} (${shortcut.hint})` : label}</TooltipContent>
    </Tooltip>
  )
}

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
