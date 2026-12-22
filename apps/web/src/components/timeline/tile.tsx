import { Link } from '@tanstack/react-router'
import { HeartIcon, Layers2Icon } from 'lucide-react'
import { type KeyboardEvent, useEffect, useState } from 'react'

import { MediaBadge } from '@/components/media-badge'
import { thumbnailUrl } from '@/lib/api/endpoints'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import { formatDuration, formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'
import type { PhotosSearch } from '@/routes/_app/_photos'

/** Thumbnails seen in this page's life; they come from the browser cache, so they show at once. */
const shown = new Set<string>()
/** A tile must stay this long before its thumbnail is asked for, so a fast scroll requests nothing it flew past. */
const REQUEST_DELAY_MS = 80
/** A thumbnail that is still being made is asked for again after these delays. */
const RETRY_DELAYS_MS = [2_000, 6_000, 18_000]

/** What a tile is called for assistive technology, such as "Photo, 31 May 2024 at 23:30, favourite". */
function assetLabel(asset: TimelineAsset): string {
  return [
    asset.kind === 'video' ? m.tile_video() : m.tile_photo(),
    asset.capture && formatWallClock(asset.capture.local),
    asset.favourite && m.tile_favourite(),
  ]
    .filter(Boolean)
    .join(', ')
}

export function Tile({
  asset,
  x,
  width,
  height,
  search,
  focusable,
  onFocus,
  onKeyDown,
}: {
  asset: TimelineAsset
  x: number
  width: number
  height: number
  search: PhotosSearch
  /** The one tile of the timeline that Tab reaches. */
  focusable: boolean
  onFocus: () => void
  onKeyDown: (event: KeyboardEvent) => void
}) {
  const placeholder = asset.thumbhash ? thumbhashUrl(asset.thumbhash) : undefined
  return (
    <Link
      to="/photos/$assetId"
      params={{ assetId: asset.id }}
      search={search}
      state={{ fromTimeline: true }}
      data-asset-id={asset.id}
      tabIndex={focusable ? 0 : -1}
      aria-label={assetLabel(asset)}
      onFocus={onFocus}
      onKeyDown={onKeyDown}
      className="absolute top-0 overflow-hidden bg-muted bg-cover bg-center outline-none focus-visible:z-10 focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
      style={{
        transform: `translateX(${x}px)`,
        width,
        height,
        backgroundImage: placeholder ? `url(${placeholder})` : undefined,
      }}
    >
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
    </Link>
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
