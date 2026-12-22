import type { AssetKind, TimelineAsset, TimelineBucket, TimelineStack } from '@/lib/api/schema.gen'

/** Sizes of the timeline for one container width. */
export interface Metrics {
  width: number
  /** The height a row aims for; rows are scaled to fill the width. */
  rowHeight: number
  gap: number
  /** A month heading with the space above it. */
  headerHeight: number
  /** The heading itself, at the bottom of `headerHeight`; it stays pinned while its month scrolls by. */
  labelHeight: number
}

/** Tiles show at most this much wider or taller than square; the thumbnail is cropped to fit. */
const MIN_ASPECT = 0.5
const MAX_ASPECT = 3
/** The aspect ratio assumed for a month whose assets are not loaded yet. */
const TYPICAL_ASPECT = 1.4

export function metricsFor(width: number): Metrics {
  if (width < 640) return { width, rowHeight: 128, gap: 2, headerHeight: 76, labelHeight: 56 }
  if (width < 1280) return { width, rowHeight: 184, gap: 4, headerHeight: 112, labelHeight: 72 }
  return { width, rowHeight: 224, gap: 4, headerHeight: 120, labelHeight: 72 }
}

/** What a grid needs of an asset to lay out and draw its tile. */
export interface GridAsset {
  id: string
  kind: AssetKind
  /** Width over height as displayed. */
  aspectRatio: number
  thumbhash?: string | null
  capture?: { local: string } | null
  durationMs?: number | null
  favourite: boolean
  raw: boolean
  stack?: TimelineStack | null
}

export interface Tile<A extends GridAsset = TimelineAsset> {
  asset: A
  x: number
  width: number
}

export interface Row<A extends GridAsset = TimelineAsset> {
  tiles: Tile<A>[]
  height: number
}

const tileAspect = (asset: GridAsset) => Math.min(MAX_ASPECT, Math.max(MIN_ASPECT, asset.aspectRatio))

/**
 * Lays the assets out in rows that fill the width at about the target height, keeping their order. The last row
 * keeps the target height instead of being stretched.
 */
export function justify<A extends GridAsset>(assets: readonly A[], { width, rowHeight, gap }: Metrics): Row<A>[] {
  const rows: Row<A>[] = []
  let pending: A[] = []
  let aspectSum = 0
  const place = (height: number) => {
    let x = 0
    const tiles = pending.map((asset) => {
      const tile = { asset, x, width: tileAspect(asset) * height }
      x += tile.width + gap
      return tile
    })
    rows.push({ tiles, height })
  }
  for (const asset of assets) {
    pending.push(asset)
    aspectSum += tileAspect(asset)
    const gaps = (pending.length - 1) * gap
    if (aspectSum * rowHeight + gaps >= width) {
      place((width - gaps) / aspectSum)
      pending = []
      aspectSum = 0
    }
  }
  if (pending.length > 0) place(rowHeight)
  return rows
}

/** The height the rows of `count` assets of typical shape take, including the gap below each row. */
export function estimateHeight(count: number, { width, rowHeight, gap }: Metrics): number {
  const perRow = Math.max(1, Math.round((width + gap) / (TYPICAL_ASPECT * rowHeight + gap)))
  const height = (width - (perRow - 1) * gap) / (perRow * TYPICAL_ASPECT)
  return Math.ceil(count / perRow) * (height + gap)
}

/** A month's state while it loads. */
export type MonthState = { status: 'loaded'; assets: TimelineAsset[] } | { status: 'pending' } | { status: 'error' }

export type Item<A extends GridAsset = TimelineAsset> =
  | { kind: 'header'; key: string; month: string; count: number; size: number }
  | { kind: 'row'; key: string; month: string; row: Row<A>; size: number }
  | { kind: 'placeholder'; key: string; month: string; size: number }
  | { kind: 'error'; key: string; month: string; size: number }

/** Where an asset's tile is: the index of its row item and of the tile in that row. */
export interface Position {
  item: number
  tile: number
}

export interface Layout<A extends GridAsset = TimelineAsset> {
  items: Item<A>[]
  positions: Map<string, Position>
}

/** The virtual list of the timeline: per month a heading, then its rows, or a placeholder until they load. */
export function layout(
  buckets: readonly TimelineBucket[],
  monthState: (month: string) => MonthState,
  metrics: Metrics,
): Layout {
  const items: Item[] = []
  const positions = new Map<string, Position>()
  for (const { month, count } of buckets) {
    items.push({ kind: 'header', key: `header:${month}`, month, count, size: metrics.headerHeight })
    const state = monthState(month)
    if (state.status === 'loaded') {
      addRows({ items, positions }, justify(state.assets, metrics), month, metrics)
    } else if (state.status === 'error') {
      items.push({ kind: 'error', key: `rest:${month}`, month, size: metrics.rowHeight })
    } else {
      items.push({ kind: 'placeholder', key: `rest:${month}`, month, size: estimateHeight(count, metrics) })
    }
  }
  return { items, positions }
}

/** The virtual list of a grid without months: its rows, in order. */
export function flatLayout<A extends GridAsset>(assets: readonly A[], metrics: Metrics): Layout<A> {
  const grid: Layout<A> = { items: [], positions: new Map() }
  addRows(grid, justify(assets, metrics), '', metrics)
  return grid
}

function addRows<A extends GridAsset>(
  { items, positions }: Layout<A>,
  rows: readonly Row<A>[],
  month: string,
  metrics: Metrics,
) {
  rows.forEach((row, index) => {
    row.tiles.forEach((tile, tileIndex) => positions.set(tile.asset.id, { item: items.length, tile: tileIndex }))
    items.push({ kind: 'row', key: `row:${month}:${index}`, month, row, size: row.height + metrics.gap })
  })
}

export type Direction = 'left' | 'right' | 'up' | 'down'

/**
 * The asset arrow key `direction` moves to from `id`: along the reading order for left and right, for up and down to
 * the tile of the row above or below whose middle is nearest to the middle of the current one. `undefined` at the ends
 * and where the next row is not loaded.
 */
export function neighbour(
  { items, positions }: Layout<GridAsset>,
  id: string,
  direction: Direction,
): string | undefined {
  const position = positions.get(id)
  const item = position && items[position.item]
  if (!position || item?.kind !== 'row') return undefined
  const tiles = item.row.tiles
  if (direction === 'left' || direction === 'right') {
    const step = direction === 'right' ? 1 : -1
    const inRow = tiles[position.tile + step]
    if (inRow) return inRow.asset.id
    const next = adjacentRow(items, position.item, step)
    return (step === 1 ? next?.tiles[0] : next?.tiles.at(-1))?.asset.id
  }
  const current = tiles[position.tile]
  const next = adjacentRow(items, position.item, direction === 'down' ? 1 : -1)
  if (!current || !next) return undefined
  const distance = (tile: Tile<GridAsset>) => Math.abs(tile.x + tile.width / 2 - (current.x + current.width / 2))
  return next.tiles.reduce((best, tile) => (distance(tile) < distance(best) ? tile : best)).asset.id
}

/** The next row from item `index` in `step` direction, past headings; none when a month in between is not loaded. */
function adjacentRow(items: readonly Item<GridAsset>[], index: number, step: 1 | -1): Row<GridAsset> | undefined {
  for (let next = index + step; next >= 0 && next < items.length; next += step) {
    const item = items[next]
    if (item?.kind === 'row') return item.row
    if (item?.kind !== 'header') return undefined
  }
  return undefined
}
