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
const MAX_ASPECT = 3

export function metricsFor(width: number): Metrics {
  if (width < 640) return { width, rowHeight: 128, gap: 2 }
  if (width < 1280) return { width, rowHeight: 184, gap: 4 }
  return { width, rowHeight: 224, gap: 4 }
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

/** A row of the grid, with the gap below it in `size`. */
export interface Item<A extends GridAsset = TimelineAsset> {
  key: string
  row: Row<A>
  size: number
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

/** The rows of a grid without months, in order. */
export function flatLayout<A extends GridAsset>(assets: readonly A[], metrics: Metrics): Layout<A> {
  const items: Item<A>[] = []
  const positions = new Map<string, Position>()
  justify(assets, metrics).forEach((row, index) => {
    row.tiles.forEach((tile, tileIndex) => positions.set(tile.asset.id, { item: items.length, tile: tileIndex }))
    items.push({ key: `row:${index}`, row, size: row.height + metrics.gap })
  })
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
