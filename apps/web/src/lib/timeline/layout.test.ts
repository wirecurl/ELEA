import { describe, expect, it } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'

import { flatLayout, justifiedRows, justify, largeMetricsFor, type Metrics, metricsFor, neighbour } from './layout'

const metrics: Metrics = { width: 1000, rowHeight: 200, gap: 4 }

const asset = (id: string, aspectRatio = 1.5): TimelineAsset => ({
  id,
  libraryId: 'library',
  contributorId: 'user',
  kind: 'image',
  aspectRatio,
  thumbhash: null,
  capture: null,
  durationMs: null,
  favourite: false,
  livePhoto: false,
  raw: false,
  stack: null,
})

const right = (row: { tiles: { x: number; width: number }[] }) => {
  const last = row.tiles.at(-1)
  return last ? last.x + last.width : 0
}

describe('justifiedRows', () => {
  const plain: Metrics = { width: 1000, rowHeight: 200, gap: 0 }

  it('breaks before the tile that overflows a row when that leaves it nearer the target height', () => {
    const rows = justifiedRows([1.5, 1.5, 1.5, 1.5], plain)

    expect(rows.map((row) => row.end)).toEqual([3, 4])
    expect(rows[0]?.height).toBeCloseTo(1000 / 4.5)
    expect(rows[1]?.height).toBe(200)
  })

  it('breaks after it when that leaves the row nearer the target height', () => {
    const rows = justifiedRows([2, 2, 1.2, 1], plain)

    expect(rows.map((row) => row.end)).toEqual([3, 4])
    expect(rows[0]?.height).toBeCloseTo(1000 / 5.2)
  })

  it('gives a tile wider than the row at the target height a row of its own, even right after a break', () => {
    expect(justifiedRows([2.5, 1], { ...plain, width: 400 })).toEqual([
      { end: 1, height: 160 },
      { end: 2, height: 200 },
    ])
    const rows = justifiedRows([1.8, 2.5], { ...plain, width: 400 })
    expect(rows.map((row) => row.end)).toEqual([1, 2])
    expect(rows[0]?.height).toBeCloseTo(400 / 1.8)
    expect(rows[1]?.height).toBeCloseTo(160)
  })

  it('counts the gaps between tiles', () => {
    // Five squares at the target height fill the width only without the gaps; with them the row is scaled down.
    expect(justifiedRows([1, 1, 1, 1, 1, 1], { width: 1000, rowHeight: 200, gap: 10 })).toEqual([
      { end: 5, height: 192 },
      { end: 6, height: 200 },
    ])
  })

  it('makes no rows without tiles', () => {
    expect(justifiedRows([], plain)).toEqual([])
  })
})

describe('justify', () => {
  it('fills each full row to the width and keeps the order and the shape of each asset', () => {
    const ratios = [1.5, 0.75, 1, 1.78, 0.56, 1.33, 1.5, 0.66, 2.2, 1, 1.5, 0.75]
    const assets = ratios.map((ratio, index) => asset(String(index), ratio))

    const rows = justify(assets, metrics)

    expect(rows.flatMap((row) => row.tiles.map((tile) => tile.asset.id))).toEqual(assets.map((a) => a.id))
    for (const row of rows.slice(0, -1)) {
      expect(right(row)).toBeCloseTo(1000)
      for (const tile of row.tiles) expect(tile.width / row.height).toBeCloseTo(tile.asset.aspectRatio)
    }
  })

  it('leaves the last row at the target height', () => {
    const rows = justify([asset('a'), asset('b'), asset('c'), asset('d'), asset('e')], metrics)

    expect(rows.map((row) => row.tiles.length)).toEqual([3, 2])
    expect(rows[1]?.height).toBe(200)
    expect(rows[1]?.tiles[1]).toMatchObject({ x: 304, width: 300 })
  })

  it('crops extreme shapes', () => {
    const rows = justify([asset('panorama', 12), asset('tower', 0.1)], { ...metrics, width: 10_000 })

    expect(rows[0]?.tiles.map((tile) => tile.width)).toEqual([500, 100])
  })

  it('makes no rows without assets', () => {
    expect(justify([], metrics)).toEqual([])
  })
})

describe('metricsFor', () => {
  it('uses smaller rows on narrow screens', () => {
    expect(metricsFor(390).rowHeight).toBeLessThan(metricsFor(1024).rowHeight)
    expect(metricsFor(1024).rowHeight).toBeLessThan(metricsFor(1600).rowHeight)
  })
})

/** Rows of four assets of 3:2. */
const fours: Metrics = { width: 1000, rowHeight: 170, gap: 4 }

describe('flatLayout', () => {
  it('lays the assets out in rows without headings, which the arrow keys walk', () => {
    const grid = flatLayout(
      ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)),
      fours,
    )

    expect(grid.items.map((item) => item.key)).toEqual(['row:0', 'row:1'])
    expect(grid.positions.get('e')).toEqual({ item: 1, tile: 0 })
    expect(neighbour(grid, 'd', 'right')).toBe('e')
    expect(neighbour(grid, 'b', 'down')).toBe('f')
  })

  it('has nothing to show for no assets', () => {
    expect(flatLayout([], metrics).items).toEqual([])
    expect(flatLayout([], metrics, { of: () => 'one', height: 90 }).items).toEqual([])
  })

  it('begins each section on a row of its own with room above it, and walks across them', () => {
    const assets = ['a1', 'a2', 'a3', 'a4', 'a5', 'b1', 'c1'].map((id) => asset(id))
    const grid = flatLayout(assets, fours, { of: ({ id }) => id.charAt(0), height: 90 })
    const plain = flatLayout(assets, fours)

    expect(grid.items.map((item) => item.row.tiles.map((tile) => tile.asset.id))).toEqual([
      ['a1', 'a2', 'a3', 'a4'],
      ['a5'],
      ['b1'],
      ['c1'],
    ])
    expect(grid.items.map((item) => item.above)).toEqual([90, undefined, 90, 90])
    expect(grid.items[0]?.size).toBe((plain.items[0]?.size ?? 0) + 90)
    expect(new Set(grid.items.map((item) => item.key)).size).toBe(4)
    expect(grid.positions.get('c1')).toEqual({ item: 3, tile: 0 })
    expect(neighbour(grid, 'a5', 'right')).toBe('b1')
    expect(neighbour(grid, 'c1', 'up')).toBe('b1')
  })

  it('draws larger tiles at every width', () => {
    for (const width of [390, 900, 1600]) {
      expect(largeMetricsFor(width).rowHeight).toBeGreaterThan(metricsFor(width).rowHeight)
    }
  })
})

describe('neighbour', () => {
  const grid = flatLayout([...['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)), asset('x', 2.5)], fours)

  it('moves along the reading order across rows', () => {
    expect(neighbour(grid, 'a', 'right')).toBe('b')
    expect(neighbour(grid, 'd', 'right')).toBe('e')
    expect(neighbour(grid, 'e', 'left')).toBe('d')
    expect(neighbour(grid, 'f', 'right')).toBe('x')
    expect(neighbour(grid, 'x', 'left')).toBe('f')
  })

  it('moves up and down to the tile nearest the middle', () => {
    expect(neighbour(grid, 'a', 'down')).toBe('e')
    expect(neighbour(grid, 'b', 'down')).toBe('f')
    expect(neighbour(grid, 'd', 'down')).toBe('x')
    expect(neighbour(grid, 'f', 'up')).toBe('b')
    expect(neighbour(grid, 'x', 'up')).toBe('c')
  })

  it('stops at the ends and at unknown assets', () => {
    expect(neighbour(grid, 'a', 'left')).toBeUndefined()
    expect(neighbour(grid, 'a', 'up')).toBeUndefined()
    expect(neighbour(grid, 'x', 'right')).toBeUndefined()
    expect(neighbour(grid, 'e', 'down')).toBeUndefined()
    expect(neighbour(grid, 'unknown', 'right')).toBeUndefined()
  })
})
