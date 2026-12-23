import type { AssetKind, TimelineAsset, TimelineStack } from '@/lib/api/schema.gen'

/** Sizes of a grid of justified rows for one container width. */
export interface Metrics {
  width: number
  /** The height a row aims for; rows are scaled to fill the width. */
  rowHeight: number
  gap: number
}

/** Tiles show at most this much wider or taller than square; the thumbnail is cropped to fit. */
const MIN_ASPECT = 0.5
const MAX_ASPECT = 2.5

/** The width over height of the tile of an asset with `aspectRatio`. */
export const tileAspect = (aspectRatio: number) => Math.min(MAX_ASPECT, Math.max(MIN_ASPECT, aspectRatio))

export function metricsFor(width: number): Metrics {
  if (width < 640) return { width, rowHeight: 128, gap: 2 }
  if (width < 1280) return { width, rowHeight: 184, gap: 4 }
  return { width, rowHeight: 224, gap: 4 }
}

/** Larger tiles, for photos that are to be judged, not only found. */
export function largeMetricsFor(width: number): Metrics {
  const metrics = metricsFor(width)
  return { ...metrics, rowHeight: Math.round(metrics.rowHeight * 1.5) }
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
  livePhoto: boolean
  raw: boolean
  stack?: TimelineStack | null
  /** Set while it has no picture: one that is on its way, or none that will come. */
  picture?: 'awaited' | 'missing'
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

/** A row of a justified layout: the index after its last tile, and its height. */
export interface RowSpan {
  end: number
  height: number
}

/**
 * Breaks tiles of the given aspect ratios into rows that fill the width at about the target height, keeping their
 * order. A row breaks before or after the tile that makes it overflow, whichever leaves its height nearer the target,
 * and is then scaled to the width. The last row keeps the target height instead of being stretched.
 */
export function justifiedRows(aspects: readonly number[], { width, rowHeight, gap }: Metrics): RowSpan[] {
  const rows: RowSpan[] = []
  let start = 0
  let sum = 0
  const fill = (end: number, total: number) => (width - (end - start - 1) * gap) / total
  for (let index = 0; index < aspects.length; index += 1) {
    const aspect = tileAspect(aspects[index] ?? 1)
    sum += aspect
    if (sum * rowHeight + (index - start) * gap < width) continue
    const withIt = fill(index + 1, sum)
    const without = index > start ? fill(index, sum - aspect) : Number.POSITIVE_INFINITY
    // Nearer as a ratio: without / rowHeight < rowHeight / withIt.
    if (without * withIt < rowHeight * rowHeight) {
      rows.push({ end: index, height: without })
      start = index
      sum = aspect
      if (aspect * rowHeight < width) continue
    }
    rows.push({ end: index + 1, height: fill(index + 1, sum) })
    start = index + 1
    sum = 0
  }
  if (start < aspects.length) rows.push({ end: aspects.length, height: rowHeight })
  return rows
}

/** Lays the assets out in justified rows, keeping their order. */
export function justify<A extends GridAsset>(assets: readonly A[], metrics: Metrics): Row<A>[] {
  let start = 0
  return justifiedRows(
    assets.map((asset) => asset.aspectRatio),
    metrics,
  ).map(({ end, height }) => {
    let x = 0
    const tiles = assets.slice(start, end).map((asset) => {
      const tile = { asset, x, width: tileAspect(asset.aspectRatio) * height }
      x += tile.width + metrics.gap
      return tile
    })
    start = end
    return { tiles, height }
  })
}

/** A row of the grid, with the gap below it in `size`. */
export interface Item<A extends GridAsset = TimelineAsset> {
  key: string
  row: Row<A>
  size: number
  /** The first row of a section has this much room above it, which is part of its size. */
  above?: number
}

/** Where an asset's tile is: the index of its row and of the tile in that row. */
export interface Position {
  item: number
  tile: number
}

export interface Layout<A extends GridAsset = TimelineAsset> {
  items: Item<A>[]
  positions: Map<string, Position>
}

/** Parts of a grid that each begin a row, with room above it for a header. */
export interface Sections<A extends GridAsset> {
  /** The section of an asset; those of one section follow each other. */
  of: (asset: A) => string
  /** The height of a header. */
  height: number
}

/** The rows of a grid without months, in order. */
export function flatLayout<A extends GridAsset>(
  assets: readonly A[],
  metrics: Metrics,
  sections?: Sections<A>,
): Layout<A> {
  const items: Item<A>[] = []
  const positions = new Map<string, Position>()
  let start = 0
  while (start < assets.length) {
    const first = assets[start]
    const section = sections && first && sections.of(first)
    const after = sections ? assets.findIndex((asset, index) => index > start && sections.of(asset) !== section) : -1
    const end = after === -1 ? assets.length : after
    justify(assets.slice(start, end), metrics).forEach((row, index) => {
      row.tiles.forEach((tile, tileIndex) => positions.set(tile.asset.id, { item: items.length, tile: tileIndex }))
      const above = index === 0 ? sections?.height : undefined
      items.push({ key: `row:${items.length}`, row, size: (above ?? 0) + row.height + metrics.gap, above })
    })
    start = end
  }
  return { items, positions }
}

export type Direction = 'left' | 'right' | 'up' | 'down'

/**
 * The asset arrow key `direction` moves to from `id`: along the reading order for left and right, for up and down to
 * the tile of the row above or below whose middle is nearest to the middle of the current one. `undefined` at the ends.
 */
export function neighbour(
  { items, positions }: Layout<GridAsset>,
  id: string,
  direction: Direction,
): string | undefined {
  const position = positions.get(id)
  const item = position && items[position.item]
  if (!position || !item) return undefined
  const tiles = item.row.tiles
  if (direction === 'left' || direction === 'right') {
    const step = direction === 'right' ? 1 : -1
    const inRow = tiles[position.tile + step]
    if (inRow) return inRow.asset.id
    const next = items[position.item + step]?.row
    return (step === 1 ? next?.tiles[0] : next?.tiles.at(-1))?.asset.id
  }
  const current = tiles[position.tile]
  const next = items[position.item + (direction === 'down' ? 1 : -1)]?.row
  if (!current || !next) return undefined
  const distance = (tile: Tile<GridAsset>) => Math.abs(tile.x + tile.width / 2 - (current.x + current.width / 2))
  return next.tiles.reduce((best, tile) => (distance(tile) < distance(best) ? tile : best)).asset.id
}
