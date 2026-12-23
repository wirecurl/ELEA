import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import { DownloadIcon, InfoIcon } from 'lucide-react'
import { type KeyboardEvent, useEffect, useRef, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { useMediaUrls } from '@/components/media-urls'
import { EditBadge } from '@/components/photo-edit/edit-badge'
import { type AssetActionsHandle, type AssetChange, AssetActions } from '@/components/selection/asset-actions'
import { Badge } from '@/components/ui/badge'
import { Button, buttonVariants } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { isApiError } from '@/lib/api/client'
import { assetQuery, originalUrl, uneditedPreviewUrl } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Asset, TimelineAsset } from '@/lib/api/schema.gen'
import { formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { DisplaySwitch } from './display-switch'
import { InfoPanel } from './info-panel'
import { LiveBadge, Media } from './media'
import { resourceName, zoomOriginal } from './resource'
import { Stage } from './stage'
import { StackStrip } from './stack-strip'
import { type Neighbour, ViewerSurface } from './surface'
import { GLASS, ToolbarButton } from './toolbar-button'
import { useFaceTools } from './use-face-tools'
import { useLivePhoto } from './use-live-photo'
import { type StackOf, useStack } from './use-stack'

const actionAsset = (asset: Asset) => ({
  id: asset.id,
  kind: asset.kind,
  libraryId: asset.libraryId,
  contributorId: asset.contributor.id,
  favourite: asset.favourite,
  archived: asset.archived,
  capture: asset.capture,
})

/** An asset of the user's libraries in the viewer, with what can be done to it and its info. */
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
  /** The assets before and after it; absent at the ends and while they load. */
  previous?: Neighbour
  next?: Neighbour
  /** Changes that take the asset out of the grid; after them the viewer moves on to a neighbour. */
  leaveAfter: readonly AssetChange[]
  onShow: (id: string) => void
  onClose: () => void
}) {
  const [infoOpen, setInfoOpen] = useState(false)
  const asset = useQuery(assetQuery(assetId))
  const urls = useMediaUrls()
  const stacked = useStack(stack, assetId)
  const listed = current ?? stacked.current
  const live = useLivePhoto(assetId, asset.data?.livePhoto ?? false)

  const edit = asset.data?.edit
  const [compared, setCompared] = useState<{ assetId: string; aspect?: number }>()
  const unedited = compared?.assetId === assetId && edit ? compared : undefined

  const faces = useFaceTools(asset.data, {
    image: (asset.data?.kind ?? listed?.kind) === 'image',
    // Its motion covers the still once its video is there, not while it is prepared or when it fails.
    still: !live || live.motion === 'still' || live.state.status !== 'ready',
    compared: unedited !== undefined,
  })

  // The neighbours while the asset was in the grid: an archived asset leaves it before the change is confirmed.
  const placed = useRef({ previous, next })
  useEffect(() => {
    if (listed) placed.current = { previous, next }
  })
  const leave = () => {
    const target = stacked.next ?? stacked.previous ?? placed.current.next ?? placed.current.previous
    if (target) onShow(target.id)
    else onClose()
  }
  const actions = useRef<AssetActionsHandle>(null)

  const onKey = (event: KeyboardEvent) => {
    if (event.key === 'i') setInfoOpen((open) => !open)
    else if (event.key === 'f') actions.current?.toggleFavourite()
    else if (event.key === 'e') actions.current?.edit()
    else if (event.key === 'r') actions.current?.turn(1)
    else if (event.key === 'R') actions.current?.turn(3)
    else if (event.key === 'c') actions.current?.copyColour()
    else if (event.key === 'v') actions.current?.pasteColour()
    else if (event.key === 't') actions.current?.askCaptureTime()
    else if (event.key === 'l') actions.current?.askLocation()
    else if (event.key === 'Delete') actions.current?.askTrash()
    else return faces.onKey(event.key)
    return true
  }

  const ground = (listed?.thumbhash && thumbhashUrl(listed.thumbhash)) || urls.thumbnail(assetId)
  const kind = (asset.data?.kind ?? listed?.kind) === 'video' ? m.tile_video() : m.tile_photo()
  const label = asset.data?.capture
    ? m.viewer_title_dated({ kind, date: formatWallClock(asset.data.capture.local) })
    : kind
  const full = asset.data && zoomOriginal(asset.data)
  const raw = listed?.raw ?? asset.data?.resources.some((resource) => resource.cameraRaw)

  return (
    <ViewerSurface
      label={label}
      assetId={assetId}
      aspect={
        unedited?.aspect ??
        listed?.aspectRatio ??
        (asset.data?.width && asset.data.height ? asset.data.width / asset.data.height : undefined)
      }
      zoomable={(asset.data?.kind ?? listed?.kind) === 'image'}
      mediaControls={(asset.data?.kind ?? listed?.kind) === 'video'}
      original={
        unedited || !full
          ? undefined
          : { url: originalUrl(assetId, full.resourceId), width: full.width, height: full.height }
      }
      tileId={gridId}
      ground={ground}
      previous={previous}
      next={next}
      onShow={onShow}
      onClose={onClose}
      onKey={onKey}
      badges={
        (live || raw || edit) && (
          <>
            {edit && (
              <EditBadge
                edit={edit}
                comparing={unedited !== undefined}
                onCompare={(comparing) => setCompared(comparing ? { assetId } : undefined)}
              />
            )}
            {live && <LiveBadge live={live} />}
            {raw && (
              <Badge className={`${GLASS} h-10 rounded-full px-3 font-semibold text-foreground`}>{m.tile_raw()}</Badge>
            )}
          </>
        )
      }
      actions={
        asset.data && (
          <div className={`${GLASS} flex items-center gap-0.5 rounded-full p-0.5`}>
            <AssetActions
              ref={actions}
              assets={[actionAsset(asset.data)]}
              onDone={(change) => leaveAfter.includes(change) && leave()}
              buttonClassName="rounded-full max-sm:size-9"
            />
            <DisplaySwitch asset={asset.data} className="rounded-full max-sm:size-9" />
            <Download asset={asset.data} />
          </div>
        )
      }
      info={
        <div className="flex gap-2">
          {faces.button}
          <ToolbarButton
            label={m.viewer_info()}
            shortcut={{ key: 'I', hint: 'I' }}
            pressed={infoOpen}
            onClick={() => setInfoOpen((open) => !open)}
            className={GLASS}
          >
            <InfoIcon />
          </ToolbarButton>
        </div>
      }
      footer={
        <div className="flex max-w-full min-w-0 flex-col items-center gap-2">
          {faces.add}
          {stacked.data && stacked.data.assets.length > 1 && (
            <StackStrip stack={stacked.data} assetId={assetId} onShow={onShow} />
          )}
        </div>
      }
      panel={
        <InfoPanel
          asset={asset.data}
          onEdit={() => actions.current?.edit()}
          onHistory={() => actions.current?.edit(true)}
          onCorrectTime={() => actions.current?.askCaptureTime()}
          onCorrectLocation={() => actions.current?.askLocation()}
          onPlaceFace={faces.begin}
          onMarkFace={faces.mark}
          onClose={() => setInfoOpen(false)}
        />
      }
      panelOpen={infoOpen && !faces.tool}
      marks={faces.marks}
      tool={faces.tool}
      onToolCancel={faces.end}
    >
      {asset.isError ? (
        <div className="flex size-full items-center justify-center p-4">
          <div className="w-full max-w-md">
            {isApiError(asset.error, 'asset_not_found') ? (
              <p className="text-center text-muted-foreground">{errorMessage(asset.error)}</p>
            ) : (
              <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
            )}
          </div>
        </div>
      ) : (
        <Media
          key={assetId}
          assetId={assetId}
          version={listed?.thumbhash}
          kind={asset.data?.kind ?? listed?.kind}
          live={live}
          still={
            <>
              <Stage assetId={assetId} version={listed?.thumbhash} />
              {unedited && (
                <img
                  src={uneditedPreviewUrl(assetId)}
                  alt=""
                  draggable={false}
                  onLoad={({ currentTarget: { naturalWidth, naturalHeight } }) =>
                    setCompared((current) => current && { ...current, aspect: naturalWidth / naturalHeight })
                  }
                  className={cn('absolute inset-0 size-full object-contain', !unedited.aspect && 'invisible')}
                />
              )}
            </>
          }
        />
      )}
    </ViewerSurface>
  )
}

/**
 * Downloads an original, directly when the asset has one file and no edit. From several, a menu chooses, which says
 * which is the edited picture and which are originals.
 */
function Download({ asset }: { asset: Asset }) {
  const [only] = asset.resources
  const edited = asset.edit?.rendering
  if (asset.resources.length === 1 && only && !edited) {
    return (
      <Tooltip>
        <TooltipTrigger
          render={
            <a
              href={originalUrl(asset.id, only.id)}
              download
              aria-label={m.viewer_download()}
              className={cn(buttonVariants({ variant: 'ghost', size: 'icon-lg' }), 'rounded-full max-sm:size-9')}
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
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={edited ? m.viewer_download_menu() : m.viewer_download()}
            className="rounded-full max-sm:size-9"
          />
        }
      >
        <DownloadIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        {edited && (
          <>
            <DropdownMenuItem render={<a href={originalUrl(asset.id, edited.id)} download />}>
              <DownloadIcon />
              {m.viewer_download_edited()}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
          </>
        )}
        <DropdownMenuGroup>
          {edited && <DropdownMenuLabel>{m.viewer_download_originals()}</DropdownMenuLabel>}
          {asset.resources.map((resource) => (
            <DropdownMenuItem key={resource.id} render={<a href={originalUrl(asset.id, resource.id)} download />}>
              <DownloadIcon />
              <span className="truncate">{resourceName(resource)}</span>
            </DropdownMenuItem>
          ))}
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
