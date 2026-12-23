import { cn } from 'cn'
import { CheckIcon } from 'lucide-react'
import { memo, type CSSProperties } from 'react'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { cachedThumbhashUrl, thumbhashColour } from '@/lib/thumbhash'
import { type Grid, rectOf } from '@/lib/timeline/grid'
import { m } from '@/paraglide/messages'

import { assetLabel } from './labels'
import { Thumbnail } from './thumbnail'
import { TileMarks } from './tile'

/** Cells at least this large have room for a pick button. */
const PICKABLE_FROM = 56
/** Cells at least this large show badges such as a video's length. */
const MARKED_FROM = 72

export interface BlockProps {
  grid: Grid
  /** The tiles of the block, as indices `[from, to)` of the grid. */
  from: number
  to: number
  /** The grid index of the first asset of the block's month. */
  first: number
  /** The assets of the month, once loaded. */
  assets: readonly TimelineAsset[] | undefined
  /** Whether the month's blurred placeholders are decoded and wanted; else tiles show their colour. */
  placeholders: boolean
  picked: ReadonlySet<string>
  /** Some asset is picked, so the pick buttons show without hovering. */
  picking: boolean
  /** The index of the tile that Tab reaches, if it is in this block. */
  tabbable: number | undefined
  /** The shared library where the user's own assets are shown beside it, to mark its assets. */
  sharedLibraryId: string | undefined
  hrefOf: (id: string) => string
}

/**
 * A run of tiles of one month. Blocks are the unit the grid mounts as it scrolls, so a block that stays on screen does
 * no work while the page moves.
 */
export const GridBlock = memo(function GridBlock({
  grid,
  from,
  to,
  first,
  assets,
  placeholders,
  picked,
  picking,
  tabbable,
  sharedLibraryId,
  hrefOf,
}: BlockProps) {
  const { cell } = grid.metrics
  const tiles = []
  for (let index = from; index < to; index += 1) {
    const rect = rectOf(grid, index)
    const position = { left: rect.x, top: rect.y, width: rect.width, height: rect.height }
    const asset = assets?.[index - first]
    if (!asset) {
      tiles.push(
        <div
          key={index}
          data-index={index}
          aria-hidden
          className="absolute origin-top-left bg-muted"
          style={position}
        />,
      )
      continue
    }
    const selected = picked.has(asset.id)
    const shared = asset.libraryId === sharedLibraryId
    // Tiles too small for a pick button go without the element around them; dense levels show a thousand.
    const pickable = cell >= PICKABLE_FROM
    const link = (
      <a
        key={asset.id}
        data-index={pickable ? undefined : index}
        href={hrefOf(asset.id)}
        data-asset-id={asset.id}
        tabIndex={index === tabbable ? 0 : -1}
        aria-label={assetLabel(asset, selected, undefined, shared)}
        className={cn(
          'absolute overflow-hidden bg-muted bg-cover bg-center outline-none select-none focus-visible:z-10 focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
          pickable ? 'inset-0' : 'origin-top-left',
        )}
        style={pickable ? background(asset, placeholders) : { ...position, ...background(asset, placeholders) }}
      >
        {/* A new thumbhash, of a new or an edited asset, arrives with its thumbnail, which is then asked for afresh. */}
        <Thumbnail key={asset.thumbhash} id={asset.id} version={asset.thumbhash} />
        {cell >= MARKED_FROM && <TileMarks asset={asset} shared={shared} />}
        {selected && (
          <span
            aria-hidden
            className="pointer-events-none absolute inset-0 bg-primary/15 ring-3 ring-primary ring-inset"
          />
        )}
      </a>
    )
    if (!pickable) {
      tiles.push(link)
      continue
    }
    tiles.push(
      <div key={asset.id} data-index={index} className="group absolute origin-top-left" style={position}>
        {link}
        <button
          type="button"
          data-pick
          tabIndex={-1}
          aria-label={selected ? m.tile_deselect() : m.tile_select()}
          aria-pressed={selected}
          className={cn(
            'absolute top-1.5 left-1.5 z-10 flex size-6 items-center justify-center rounded-full border-2 border-scrim-foreground bg-scrim/40 text-primary-foreground opacity-0 shadow group-hover:opacity-100 focus-visible:opacity-100',
            (picking || selected) && 'opacity-100',
            selected && 'border-primary bg-primary',
          )}
        >
          {selected && <CheckIcon className="size-4" strokeWidth={3} />}
        </button>
      </div>,
    )
  }
  return tiles
})

/** The placeholder a tile shows until its thumbnail is there: its colour, and over it the blurred image once loaded. */
function background(asset: TimelineAsset, blurred: boolean): CSSProperties | undefined {
  if (!asset.thumbhash) return undefined
  const url = blurred ? cachedThumbhashUrl(asset.thumbhash) : undefined
  return { backgroundColor: thumbhashColour(asset.thumbhash), backgroundImage: url && `url(${url})` }
}
