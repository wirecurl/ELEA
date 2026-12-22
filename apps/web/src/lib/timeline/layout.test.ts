import { describe, expect, it } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'

import {
  estimateHeight,
  flatLayout,
  justify,
  layout,
  type Metrics,
  metricsFor,
  type MonthState,
  neighbour,
} from './layout'

const metrics: Metrics = { width: 1000, rowHeight: 200, gap: 4, headerHeight: 100, labelHeight: 60 }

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
  raw: false,
  stack: null,
})

const right = (row: { tiles: { x: number; width: number }[] }) => {
  const last = row.tiles.at(-1)
  return last ? last.x + last.width : 0
}

describe('justify', () => {
  it('fills each full row to the width and keeps the order', () => {
    const assets = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'].map((id) => asset(id))

    const rows = justify(assets, metrics)

    expect(rows.flatMap((row) => row.tiles.map((tile) => tile.asset.id))).toEqual(assets.map((a) => a.id))
    for (const row of rows.slice(0, -1)) {
      expect(right(row)).toBeCloseTo(1000)
      expect(row.height).toBeLessThanOrEqual(200)
      for (const tile of row.tiles) expect(tile.width / row.height).toBeCloseTo(1.5)
    }
  })

  it('leaves the last row at the target height', () => {
    const rows = justify([asset('a'), asset('b'), asset('c'), asset('d'), asset('e')], metrics)

    expect(rows.map((row) => row.tiles.length)).toEqual([4, 1])
    expect(rows[1]?.height).toBe(200)
    expect(rows[1]?.tiles[0]).toMatchObject({ x: 0, width: 300 })
  })

  it('crops extreme shapes', () => {
    const rows = justify([asset('panorama', 12), asset('tower', 0.1)], { ...metrics, width: 10_000 })

    expect(rows[0]?.tiles.map((tile) => tile.width)).toEqual([600, 100])
  })

  it('puts an asset wider than the width in a row of its own', () => {
    const rows = justify([asset('a', 3), asset('b')], { ...metrics, width: 500 })

    expect(rows.map((row) => row.tiles.map((tile) => tile.asset.id))).toEqual([['a'], ['b']])
    expect(rows[0]?.tiles[0]?.width).toBeCloseTo(500)
  })

  it('makes no rows without assets', () => {
    expect(justify([], metrics)).toEqual([])
  })
})

describe('estimateHeight', () => {
  it('comes close to the height of typical assets', () => {
    const assets = Array.from({ length: 50 }, (_, index) => asset(String(index), index % 2 ? 4 / 3 : 3 / 2))
    const actual = justify(assets, metrics).reduce((sum, row) => sum + row.height + metrics.gap, 0)

    expect(Math.abs(estimateHeight(50, metrics) - actual) / actual).toBeLessThan(0.1)
  })

  it('is zero for nothing and keeps at least one tile per row when narrow', () => {
    expect(estimateHeight(0, metrics)).toBe(0)
    expect(estimateHeight(3, { ...metrics, width: 100 })).toBeGreaterThan(0)
  })
})

describe('metricsFor', () => {
  it('uses smaller rows on narrow screens', () => {
    expect(metricsFor(390).rowHeight).toBeLessThan(metricsFor(1024).rowHeight)
    expect(metricsFor(1024).rowHeight).toBeLessThan(metricsFor(1600).rowHeight)
  })
})

const months: Record<string, MonthState> = {
  '2024-06': { status: 'loaded', assets: ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)) },
  '2024-05': { status: 'pending' },
  '2024-04': { status: 'error' },
  '2024-03': { status: 'loaded', assets: [asset('x'), asset('y')] },
}
const state = (month: string): MonthState => months[month] ?? { status: 'pending' }
const buckets = [
  { month: '2024-06', count: 6 },
  { month: '2024-05', count: 20 },
  { month: '2024-04', count: 3 },
  { month: '2024-03', count: 2 },
]

describe('layout', () => {
  it('heads each month and shows rows, a placeholder sized like its assets or an error by its state', () => {
    const { items, positions } = layout(buckets, state, metrics)

    expect(items.map((item) => item.key)).toEqual([
      'header:2024-06',
      'row:2024-06:0',
      'row:2024-06:1',
      'header:2024-05',
      'rest:2024-05',
      'header:2024-04',
      'rest:2024-04',
      'header:2024-03',
      'row:2024-03:0',
    ])
    expect(items.map((item) => item.kind)).toEqual([
      'header',
      'row',
      'row',
      'header',
      'placeholder',
      'header',
      'error',
      'header',
      'row',
    ])
    expect(items[0]).toMatchObject({ count: 6, size: 100 })
    expect(items[4]?.size).toBe(estimateHeight(20, metrics))
    expect(items[6]?.size).toBe(200)
    expect(positions.get('e')).toEqual({ item: 2, tile: 0 })
    expect(positions.get('y')).toEqual({ item: 8, tile: 1 })
  })
})

describe('flatLayout', () => {
  it('lays the assets out in rows without headings, which the arrow keys walk', () => {
    const grid = flatLayout(
      ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)),
      metrics,
    )

    expect(grid.items.map((item) => item.kind)).toEqual(['row', 'row'])
    expect(grid.positions.get('e')).toEqual({ item: 1, tile: 0 })
    expect(neighbour(grid, 'd', 'right')).toBe('e')
    expect(neighbour(grid, 'b', 'down')).toBe('f')
  })

  it('has nothing to show for no assets', () => {
    expect(flatLayout([], metrics).items).toEqual([])
  })
})

describe('neighbour', () => {
  const twoMonths = layout(
    [
      { month: '2024-06', count: 6 },
      { month: '2024-05', count: 3 },
    ],
    (month) =>
      month === '2024-06'
        ? { status: 'loaded', assets: ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)) }
        : { status: 'loaded', assets: [asset('x', 3), asset('y'), asset('z')] },
    metrics,
  )

  it('moves along the reading order across rows and months', () => {
    expect(neighbour(twoMonths, 'a', 'right')).toBe('b')
    expect(neighbour(twoMonths, 'd', 'right')).toBe('e')
    expect(neighbour(twoMonths, 'e', 'left')).toBe('d')
    expect(neighbour(twoMonths, 'f', 'right')).toBe('x')
    expect(neighbour(twoMonths, 'x', 'left')).toBe('f')
  })

  it('moves up and down to the tile nearest the middle', () => {
    expect(neighbour(twoMonths, 'a', 'down')).toBe('e')
    expect(neighbour(twoMonths, 'b', 'down')).toBe('f')
    expect(neighbour(twoMonths, 'd', 'down')).toBe('f')
    expect(neighbour(twoMonths, 'f', 'up')).toBe('b')
    expect(neighbour(twoMonths, 'e', 'up')).toBe('a')
    expect(neighbour(twoMonths, 'e', 'down')).toBe('x')
  })

  it('stops at the ends, at unknown assets and before months that are not loaded', () => {
    expect(neighbour(twoMonths, 'a', 'left')).toBeUndefined()
    expect(neighbour(twoMonths, 'a', 'up')).toBeUndefined()
    expect(neighbour(twoMonths, 'z', 'right')).toBeUndefined()
    expect(neighbour(twoMonths, 'unknown', 'right')).toBeUndefined()

    const gap = layout(buckets, state, metrics)
    expect(neighbour(gap, 'f', 'right')).toBeUndefined()
    expect(neighbour(gap, 'e', 'down')).toBeUndefined()
    expect(neighbour(gap, 'x', 'up')).toBeUndefined()
  })
})
