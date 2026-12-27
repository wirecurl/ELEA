import { Link } from '@tanstack/react-router'
import { cn } from 'cn'
import {
  CheckIcon,
  CircleDotDashedIcon,
  HeartIcon,
  HourglassIcon,
  ImageOffIcon,
  Layers2Icon,
  UsersIcon,
} from 'lucide-react'
import type { KeyboardEvent, MouseEvent, ReactNode } from 'react'

import { MediaBadge } from '@/components/media-badge'
import { formatDuration } from '@/lib/format'
import type { GuestFileFilter } from '@/lib/api/schema.gen'
import type { MemoryOf } from '@/lib/memories'
import type { SearchOf } from '@/lib/search'
import { thumbhashUrl } from '@/lib/thumbhash'
import type { GridAsset } from '@/lib/timeline/layout'
import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { assetLabel } from './labels'
import { Thumbnail } from './thumbnail'
import { tileLink } from './tile-link'

/** An icon straight on a photo, legible on any image. */
const MARK = 'size-4 text-scrim-foreground drop-shadow'

/** Picking a tile into the selection of its grid. */
export interface TilePick {
  selected: boolean
  /** Some tile is picked, so a click picks instead of opening. */
  active: boolean
  /** `range` extends the selection to this tile, as Shift does. */
  onPick: (range: boolean) => void
}

/** A line at the foot of a tile: a text, or how it is `shown` and what it says to who cannot see it. */
export type TileNote = string | { label: string; shown: ReactNode }

/** Where a tile opens its asset: the viewer over a timeline, an album, a link, a search, a memory or guests' files. */
export type TileOpen =
  | { timeline: TimelineOf }
  | { albumId: string }
  | { linkToken: string }
  | { search: SearchOf }
  | { memory: MemoryOf }
  | { guests: GuestFileFilter }
  | { hidden: true }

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
  note,
}: {
  asset: GridAsset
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
  /** A line at the foot of the tile, such as the days an asset has left in the trash; it replaces the badges there. */
  note?: TileNote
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
    'aria-label': assetLabel(asset, selected, typeof note === 'object' ? note.label : note),
    onFocus,
    onKeyDown,
    onClick,
    className:
      'absolute inset-0 overflow-hidden bg-muted bg-cover bg-center outline-none select-none focus-visible:z-10 focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
    style: { backgroundImage: placeholder ? `url(${placeholder})` : undefined },
  }
  const content = (
    <>
      {asset.picture === undefined ? (
        <Thumbnail id={asset.id} version={asset.thumbhash} />
      ) : (
        <span className="absolute inset-0 flex items-center justify-center text-muted-foreground">
          {asset.picture === 'awaited' ? <HourglassIcon aria-hidden /> : <ImageOffIcon aria-hidden />}
        </span>
      )}
      <TileMarks asset={asset} note={note} />
      {selected && (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 bg-primary/15 ring-3 ring-primary ring-inset"
        />
      )}
    </>
  )

  return (
    <div
      data-tile={asset.id}
      className="group absolute top-0"
      style={{ transform: `translateX(${x}px)`, width, height }}
    >
      {open ? (
        <Link {...tileLink(open, asset.id)} {...shared}>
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

/**
 * The badges over a tile: the shared library, stack size and RAW, favourite, video length and motion, or a note in place
 * of those at the foot. `shared` marks an asset of the shared library where the user's own are beside it.
 */
export function TileMarks({ asset, shared = false, note }: { asset: GridAsset; shared?: boolean; note?: TileNote }) {
  return (
    <>
      {/* From the right as far as there is room: what does not fit wraps below the height of the row. */}
      <span className="pointer-events-none absolute inset-x-1 top-1.5 flex h-5 flex-row-reverse flex-wrap content-start gap-x-1 gap-y-2 overflow-hidden px-0.5">
        {shared && <UsersIcon data-mark="shared" aria-hidden className={MARK} />}
        {asset.stack && asset.stack.size > 1 && (
          <MediaBadge className="h-4 gap-0.5 px-1">
            <Layers2Icon aria-hidden className="size-3" />
            {asset.stack.size}
          </MediaBadge>
        )}
        {asset.raw && <MediaBadge className="h-4 gap-0.5 px-1">{m.tile_raw()}</MediaBadge>}
      </span>
      {note ? (
        <span
          className={cn(
            'pointer-events-none absolute inset-x-0 bottom-0 truncate px-2 text-left text-xs font-medium text-scrim-foreground',
            typeof note === 'object'
              ? // Over a photo of text, only a ground of its own keeps it legible.
                'bg-scrim py-1.5 backdrop-blur-md'
              : 'bg-linear-to-t from-scrim/80 to-transparent pt-6 pb-1.5',
          )}
        >
          {typeof note === 'object' ? note.shown : note}
        </span>
      ) : (
        <span className="pointer-events-none absolute inset-x-1.5 bottom-1.5 flex items-end justify-between gap-1">
          {asset.favourite ? <HeartIcon aria-hidden className={cn(MARK, 'fill-scrim-foreground')} /> : <span />}
          {asset.kind === 'video' && typeof asset.durationMs === 'number' && (
            <MediaBadge className="h-4 gap-0.5 px-1">{formatDuration(asset.durationMs)}</MediaBadge>
          )}
          {asset.livePhoto && <CircleDotDashedIcon data-mark="live" aria-hidden className={MARK} />}
        </span>
      )}
    </>
  )
}
