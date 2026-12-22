import { describe, expect, it } from 'vitest'

import {
  defaultLevel,
  type Grid,
  gridLayout,
  gridMetrics,
  levelCount,
  monthAt,
  monthOfIndex,
  monthsIn,
  neighbourOf,
  rectOf,
  shapeOf,
  tileAt,
  tilesIn,
} from './grid'

const PHONE = 358
const DESKTOP = 1570

/** The level with `columns` columns. */
const level = (columns: number) => [2, 3, 5, 8, 12, 18, 28, 44].indexOf(columns)

function overlaps(grid: Grid) {
  const rects = Array.from({ length: grid.x.length }, (_, index) => rectOf(grid, index))
  return rects.some((a, i) =>
    rects.some(
      (b, j) => i < j && a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height,
    ),
  )
}

describe('zoom levels', () => {
  it('offers the levels whose cells are still large enough to see', () => {
    expect(levelCount(DESKTOP)).toBe(8)
    expect(levelCount(PHONE)).toBe(6)
    expect(levelCount(100)).toBe(3)
  })

  it('opens at cells of about 190 pixels on a large screen and 110 on a phone', () => {
    expect(gridMetrics(DESKTOP, defaultLevel(DESKTOP)).columns).toBe(8)
    expect(gridMetrics(PHONE, defaultLevel(PHONE)).columns).toBe(3)
  })

  it('keeps photos close together, a hairline apart at dense levels, with headings up to 18 columns', () => {
    const roomy = gridMetrics(DESKTOP, level(8))
    expect(roomy).toMatchObject({ columns: 8, gap: 2, mosaic: true, sections: true })
    expect(roomy.cell * 8 + 7 * 2).toBeCloseTo(DESKTOP)
    expect(gridMetrics(DESKTOP, level(12))).toMatchObject({ gap: 1, mosaic: false, sections: true })
    expect(gridMetrics(DESKTOP, level(28))).toMatchObject({ sections: false })
    expect(gridMetrics(PHONE, level(8))).toMatchObject({ gap: 2, mosaic: true })
    expect(gridMetrics(PHONE, 0).headingHeight).toBeLessThan(roomy.headingHeight)
  })
})

describe('wide screens', () => {
  const WIDE = 2300

  it('open at 12 columns and keep them a mosaic, their cells being as large as on a smaller screen', () => {
    const metrics = gridMetrics(WIDE, defaultLevel(WIDE))
    expect(metrics).toMatchObject({ columns: 12, gap: 2, mosaic: true })
    expect(metrics.cell * 12 + 11 * 2).toBeCloseTo(WIDE)
    const grid = gridLayout([{ month: '2024-06', shapes: 'S' + 's'.repeat(30) }], metrics)
    expect(rectOf(grid, 0).width).toBeCloseTo(metrics.cell * 2 + metrics.gap)
  })

  it('leave denser levels with small cells as plain rows', () => {
    expect(gridMetrics(WIDE, level(18))).toMatchObject({ gap: 1, mosaic: false })
  })
})

describe('shapes', () => {
  it('tells wide, tall and square assets apart, upper case for a favourite, as the server does', () => {
    expect(shapeOf({ aspectRatio: 1.5, favourite: false })).toBe('l')
    expect(shapeOf({ aspectRatio: 1.25, favourite: false })).toBe('s')
    expect(shapeOf({ aspectRatio: 0.8, favourite: false })).toBe('s')
    expect(shapeOf({ aspectRatio: 0.75, favourite: true })).toBe('P')
    expect(shapeOf({ aspectRatio: 1, favourite: true })).toBe('S')
  })
})

describe('grid layout', () => {
  it('heads each month and lays its photos out in rows below, with room between months', () => {
    const metrics = gridMetrics(1000, level(12))
    const grid = gridLayout(
      [
        { month: '2024-06', shapes: 's'.repeat(13) },
        { month: '2024-05', shapes: 'lp' },
      ],
      metrics,
    )
    const pitch = metrics.cell + metrics.gap
    const [june, may] = grid.months
    expect(june).toEqual({
      month: '2024-06',
      first: 0,
      count: 13,
      top: 0,
      rowsTop: metrics.headingHeight,
      bottom: metrics.headingHeight + 2 * pitch - metrics.gap,
    })
    expect(rectOf(grid, 12)).toEqual({
      x: 0,
      y: metrics.headingHeight + pitch,
      width: metrics.cell,
      height: metrics.cell,
    })
    expect(may?.top).toBe((june?.bottom ?? 0) + metrics.monthGap)
    expect(rectOf(grid, 14).x).toBeCloseTo(pitch)
    expect(grid.height).toBe(may?.bottom)
  })

  it('runs the months on in one grid without headings at the densest levels', () => {
    const metrics = gridMetrics(1000, level(28))
    const grid = gridLayout(
      [
        { month: '2024-06', shapes: 's'.repeat(30) },
        { month: '2024-05', shapes: 's'.repeat(3) },
      ],
      metrics,
    )
    const pitch = metrics.cell + metrics.gap
    expect(rectOf(grid, 30)).toMatchObject({ x: 2 * pitch, y: pitch })
    expect(grid.months[1]).toMatchObject({ top: pitch, rowsTop: pitch })
    expect(grid.height).toBeCloseTo(2 * pitch - metrics.gap)
  })

  it('lays a month out as a mosaic that fills the width in reading order without overlaps', () => {
    const metrics = gridMetrics(DESKTOP, level(8))
    const shapes = 'lpslSllpssplslspPslpllsspslsslpssllpslps'
    const grid = gridLayout([{ month: '2023-08', shapes }], metrics)

    expect(overlaps(grid)).toBe(false)
    const rects = Array.from({ length: shapes.length }, (_, index) => rectOf(grid, index))
    for (const [index, rect] of rects.entries()) {
      expect(rect.x + rect.width).toBeLessThanOrEqual(DESKTOP + 0.01)
      expect(rect.y).toBeGreaterThanOrEqual(rects[index - 1]?.y ?? 0)
    }
    // A favourite takes four cells.
    expect(rects[4]).toMatchObject({ width: 2 * metrics.cell + metrics.gap, height: 2 * metrics.cell + metrics.gap })
    expect(gridLayout([{ month: '2023-08', shapes }], metrics)).toEqual(grid)
  })

  it('lets some wide photos span two cells across and some tall ones two cells down', () => {
    const metrics = gridMetrics(DESKTOP, level(8))
    const wide = gridLayout([{ month: '2023-08', shapes: 'l'.repeat(60) }], metrics)
    const tall = gridLayout([{ month: '2023-08', shapes: 'p'.repeat(60) }], metrics)
    const spans = (grid: Grid, across: boolean) =>
      Array.from({ length: 60 }, (_, index) => rectOf(grid, index)).filter((rect) =>
        across
          ? rect.width > metrics.cell && rect.height === metrics.cell
          : rect.height > metrics.cell && rect.width === metrics.cell,
      ).length
    expect(spans(wide, true)).toBeGreaterThan(5)
    expect(spans(wide, false)).toBe(0)
    expect(spans(tall, false)).toBeGreaterThan(3)
    expect(overlaps(wide) || overlaps(tall)).toBe(false)
  })

  it('keeps a mosaic of a few photos to single cells', () => {
    const metrics = gridMetrics(DESKTOP, level(8))
    const grid = gridLayout([{ month: '2023-08', shapes: 'LPl' }], metrics)
    for (let index = 0; index < 3; index += 1) {
      expect(rectOf(grid, index)).toMatchObject({ y: metrics.headingHeight, height: metrics.cell })
    }
    expect(grid.height).toBeCloseTo(metrics.headingHeight + metrics.cell)
  })

  it('lays a mosaic out the same whatever other months there are', () => {
    const metrics = gridMetrics(DESKTOP, level(5))
    const alone = gridLayout([{ month: '2023-08', shapes: 'lpslsllpss' }], metrics)
    const after = gridLayout(
      [
        { month: '2023-09', shapes: 'ssss' },
        { month: '2023-08', shapes: 'lpslsllpss' },
      ],
      metrics,
    )
    const shift = (after.months[1]?.rowsTop ?? 0) - (alone.months[0]?.rowsTop ?? 0)
    for (let index = 0; index < 10; index += 1) {
      expect(rectOf(after, index + 4)).toEqual({ ...rectOf(alone, index), y: rectOf(alone, index).y + shift })
    }
  })
})

describe('finding tiles', () => {
  const metrics = gridMetrics(1000, level(12))
  const pitch = metrics.cell + metrics.gap
  const grid = gridLayout(
    [
      { month: '2024-06', shapes: 's'.repeat(26) },
      { month: '2024-05', shapes: 's'.repeat(5) },
      { month: '2024-04', shapes: 's' },
    ],
    metrics,
  )
  const [june, may] = grid.months

  it('finds the tiles and months in a range of the grid', () => {
    expect(tilesIn(grid, 0, metrics.headingHeight - 1)).toEqual([0, 0])
    expect(tilesIn(grid, metrics.headingHeight, metrics.headingHeight + pitch - 1)).toEqual([0, 12])
    expect(tilesIn(grid, (may?.rowsTop ?? 0) + 1, grid.height)).toEqual([26, 32])
    expect(monthsIn(grid, 0, 10)).toEqual([0, 1])
    expect(monthsIn(grid, (june?.bottom ?? 0) + 1, (may?.top ?? 0) + 1)).toEqual([1, 2])
    expect(monthsIn(grid, grid.height + 10, grid.height + 20)).toEqual([3, 3])
  })

  it('names the month whose photos have reached a line', () => {
    expect(monthAt(grid, 0)).toBe(-1)
    expect(monthAt(grid, metrics.headingHeight)).toBe(0)
    expect(monthAt(grid, (may?.top ?? 0) + 1)).toBe(0)
    expect(monthAt(grid, may?.rowsTop ?? 0)).toBe(1)
    expect(monthOfIndex(grid, 25)).toBe(0)
    expect(monthOfIndex(grid, 26)).toBe(1)
    expect(monthOfIndex(grid, 31)).toBe(2)
  })

  it('finds the tile under a point, or the nearest below over a heading', () => {
    expect(tileAt(grid, pitch + 1, metrics.headingHeight + pitch + 1)).toBe(13)
    expect(tileAt(grid, 5, (may?.top ?? 0) + 1)).toBe(26)
    expect(tileAt(grid, 5, grid.height + 100)).toBe(31)
    expect(tileAt(gridLayout([], metrics), 0, 0)).toBeUndefined()
  })

  it('moves along the reading order and to the nearest tile in the row above or below, across months', () => {
    expect(neighbourOf(grid, 0, 'left')).toBeUndefined()
    expect(neighbourOf(grid, 11, 'right')).toBe(12)
    expect(neighbourOf(grid, 31, 'right')).toBeUndefined()
    expect(neighbourOf(grid, 3, 'down')).toBe(15)
    expect(neighbourOf(grid, 15, 'up')).toBe(3)
    expect(neighbourOf(grid, 3, 'up')).toBeUndefined()
    // June ends with two tiles in its last row: the nearer one is taken, and only below it comes May.
    expect(neighbourOf(grid, 20, 'down')).toBe(25)
    expect(neighbourOf(grid, 24, 'down')).toBe(26)
    expect(neighbourOf(grid, 28, 'up')).toBe(25)
    expect(neighbourOf(grid, 31, 'up')).toBe(26)
    expect(neighbourOf(grid, 31, 'down')).toBeUndefined()
  })

  it('moves down past a tile two cells tall in a mosaic', () => {
    const mosaic = gridLayout([{ month: '2024-06', shapes: 'S' + 's'.repeat(30) }], gridMetrics(DESKTOP, level(8)))
    expect(rectOf(mosaic, 0).height).toBeGreaterThan(gridMetrics(DESKTOP, level(8)).cell)
    const below = neighbourOf(mosaic, 0, 'down')
    expect(below).toBeDefined()
    expect(rectOf(mosaic, below ?? 0).y).toBeGreaterThan(rectOf(mosaic, 0).y + rectOf(mosaic, 0).height)
    expect(neighbourOf(mosaic, below ?? 0, 'up')).toBe(0)
  })
})
