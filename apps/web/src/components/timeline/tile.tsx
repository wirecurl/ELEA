import { Link } from '@tanstack/react-router'
import { cn } from 'cn'
import { CheckIcon, HeartIcon, Layers2Icon } from 'lucide-react'
import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useState } from 'react'

import { MediaBadge } from '@/components/media-badge'
import { thumbnailUrl } from '@/lib/api/endpoints'
import type { TimelineAsset, TimelineView } from '@/lib/api/schema.gen'
import { formatDuration, formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { type PhotosSearch, VIEW_ROUTES } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** Thumbnails seen in this page's life; they come from the browser cache, so they show at once. */
const shown = new Set<string>()
/** A tile must stay this long before its thumbnail is asked for, so a fast scroll requests nothing it flew past. */
const REQUEST_DELAY_MS = 80
/** A thumbnail that is still being made is asked for again after these delays. */
const RETRY_DELAYS_MS = [2_000, 6_000, 18_000]

/** What a tile is called for assistive technology, such as "Photo, 31 May 2024 at 23:30, favourite". */
function assetLabel(asset: TimelineAsset, selected: boolean): string {
  return [
    asset.kind === 'video' ? m.tile_video() : m.tile_photo(),
    asset.capture && formatWallClock(asset.capture.local),
    asset.favourite && m.tile_favourite(),
    selected && m.tile_selected(),
  ]
    .filter(Boolean)
    .join(', ')
}

/** Picking a tile into the selection of its grid. */
export interface TilePick {
  selected: boolean
  /** Some tile is picked, so a click picks instead of opening. */
  active: boolean
  /** `range` extends the selection to this tile, as Shift does. */
  onPick: (range: boolean) => void
}

/** Where a tile opens its asset: the viewer over a timeline view. */
export interface TileOpen {
  view: TimelineView
  search: PhotosSearch
}

export function Tile({
  asset,
  x,
  width,
  height,
  open,
  pick,
  focusable,
  onFocus,
  onKeyDown,
  children,
}: {
  asset: TimelineAsset
  x: number
  width: number
  height: number
  /** Without it, a click picks the tile. */
  open?: TileOpen
  pick?: TilePick
  /** The one tile of the grid that Tab reaches. */
  focusable: boolean
  onFocus: () => void
  onKeyDown: (event: KeyboardEvent) => void
  /** More to show over the photo, such as the days an asset has left in the trash. */
  children?: ReactNode
}) {
  const placeholder = asset.thumbhash ? thumbhashUrl(asset.thumbhash) : undefined
  const selected = pick?.selected ?? false
  const onClick = (event: MouseEvent) => {
    if (!pick || (open && !pick.active && !event.shiftKey)) return
    event.preventDefault()
    pick.onPick(event.shiftKey)
  }
  const shared = {
    'data-asset-id': asset.id,
    tabIndex: focusable ? 0 : -1,
    'aria-label': assetLabel(asset, selected),
    onFocus,
    onKeyDown,
    onClick,
    className:
      'absolute inset-0 overflow-hidden bg-muted bg-cover bg-center outline-none focus-visible:z-10 focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
    style: { backgroundImage: placeholder ? `url(${placeholder})` : undefined },
  }
  const content = (
    <>
      {/* A new asset's thumbhash arrives with its thumbnail, which is then asked for afresh. */}
      <Thumbnail key={asset.thumbhash ? 'made' : 'pending'} id={asset.id} />
      <span className="pointer-events-none absolute inset-x-1.5 top-1.5 flex justify-end gap-1">
        {asset.raw && <MediaBadge className="h-4 gap-0.5 px-1">{m.tile_raw()}</MediaBadge>}
        {asset.stack && asset.stack.size > 1 && (
          <MediaBadge className="h-4 gap-0.5 px-1">
            <Layers2Icon aria-hidden className="size-3" />
            {asset.stack.size}
          </MediaBadge>
        )}
      </span>
      <span className="pointer-events-none absolute inset-x-1.5 bottom-1.5 flex items-end justify-between gap-1">
        {asset.favourite ? (
          <HeartIcon aria-hidden className="size-4 fill-scrim-foreground text-scrim-foreground drop-shadow" />
        ) : (
          <span />
        )}
        {asset.kind === 'video' && typeof asset.durationMs === 'number' && (
          <MediaBadge className="h-4 gap-0.5 px-1">{formatDuration(asset.durationMs)}</MediaBadge>
        )}
      </span>
      {children}
      {selected && (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 bg-primary/15 ring-3 ring-primary ring-inset"
        />
      )}
    </>
  )

  return (
    <div className="group absolute top-0" style={{ transform: `translateX(${x}px)`, width, height }}>
      {open ? (
        <Link
          to={VIEW_ROUTES[open.view].asset}
          params={{ assetId: asset.id }}
          search={open.search}
          state={{ fromTimeline: true }}
          {...shared}
        >
          {content}
        </Link>
      ) : (
        <button type="button" aria-pressed={selected} {...shared}>
          {content}
        </button>
      )}
      {pick && (
        <button
          type="button"
          tabIndex={-1}
          aria-label={selected ? m.tile_deselect() : m.tile_select()}
          aria-pressed={selected}
          onClick={(event) => pick.onPick(event.shiftKey)}
          className={cn(
            'absolute top-1.5 left-1.5 z-10 flex size-6 items-center justify-center rounded-full border-2 border-scrim-foreground bg-scrim/40 text-primary-foreground opacity-0 shadow transition-opacity group-hover:opacity-100 focus-visible:opacity-100 motion-reduce:transition-none',
            (pick.active || selected) && 'opacity-100',
            selected && 'border-primary bg-primary',
          )}
        >
          {selected && <CheckIcon className="size-4" strokeWidth={3} />}
        </button>
      )}
    </div>
  )
}

function Thumbnail({ id }: { id: string }) {
  const [requested, setRequested] = useState(() => shown.has(id))
  const [attempt, setAttempt] = useState(0)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    if (requested) return
    const timer = setTimeout(() => setRequested(true), REQUEST_DELAY_MS)
    return () => clearTimeout(timer)
  }, [requested])

  useEffect(() => {
    if (!failed) return
    const delay = RETRY_DELAYS_MS[attempt]
    if (delay === undefined) return
    const timer = setTimeout(() => {
      setFailed(false)
      setAttempt(attempt + 1)
    }, delay)
    return () => clearTimeout(timer)
  }, [failed, attempt])

  if (!requested || failed) return null
  return (
    <img
      key={attempt}
      src={attempt === 0 ? thumbnailUrl(id) : `${thumbnailUrl(id)}?attempt=${attempt}`}
      alt=""
      decoding="async"
      draggable={false}
      onLoad={() => shown.add(id)}
      onError={() => setFailed(true)}
      className="size-full object-cover"
    />
  )
}
