import { describe, expect, it } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'

import { flatLayout, justify, type Metrics, metricsFor, neighbour } from './layout'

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

describe('metricsFor', () => {
  it('uses smaller rows on narrow screens', () => {
    expect(metricsFor(390).rowHeight).toBeLessThan(metricsFor(1024).rowHeight)
    expect(metricsFor(1024).rowHeight).toBeLessThan(metricsFor(1600).rowHeight)
  })
})

describe('flatLayout', () => {
  it('lays the assets out in rows without headings, which the arrow keys walk', () => {
    const grid = flatLayout(
      ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)),
      metrics,
    )

    expect(grid.items.map((item) => item.key)).toEqual(['row:0', 'row:1'])
    expect(grid.positions.get('e')).toEqual({ item: 1, tile: 0 })
    expect(neighbour(grid, 'd', 'right')).toBe('e')
    expect(neighbour(grid, 'b', 'down')).toBe('f')
  })

  it('has nothing to show for no assets', () => {
    expect(flatLayout([], metrics).items).toEqual([])
  })
})

describe('neighbour', () => {
  const grid = flatLayout([...['a', 'b', 'c', 'd', 'e', 'f'].map((id) => asset(id)), asset('x', 3)], metrics)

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
    expect(neighbour(grid, 'x', 'up')).toBe('d')
  })

  it('stops at the ends and at unknown assets', () => {
    expect(neighbour(grid, 'a', 'left')).toBeUndefined()
    expect(neighbour(grid, 'a', 'up')).toBeUndefined()
    expect(neighbour(grid, 'x', 'right')).toBeUndefined()
    expect(neighbour(grid, 'e', 'down')).toBeUndefined()
    expect(neighbour(grid, 'unknown', 'right')).toBeUndefined()
  })
})
