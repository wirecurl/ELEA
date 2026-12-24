import { describe, expect, it } from 'vitest'

import { aspectCode, aspectOf } from './aspects'
import {
  defaultLevel,
  type Grid,
  gridLayout,
  gridMetrics,
  levelCount,
  monthAt,
  monthsIn,
  neighbourOf,
  type Rect,
  rectOf,
  tileAt,
  tilesIn,
} from './grid'

const PHONE = 358
const DESKTOP = 1570

/** The level with `columns` columns. */
const level = (columns: number) => [2, 3, 5, 8, 12, 18, 28, 44].indexOf(columns)

/** The characters of `TimelineBucket.aspects` for these aspect ratios. */
const aspects = (...ratios: number[]) => ratios.map(aspectCode).join('')

/** Photos of a household: landscape and portrait of 4:3, 3:2 and 16:9, squares, a panorama and a screenshot. */
const MIXED = aspects(1.5, 0.75, 1, 1.78, 0.5625, 1.33, 4, 1.5, 0.66, 0.2, 1, 1.5, 0.75, 1.78, 1.33, 1.5, 0.75, 1.5, 2)

const rects = (grid: Grid) => Array.from({ length: grid.x.length }, (_, index) => rectOf(grid, index))

function overlaps(grid: Grid) {
  const all = rects(grid)
  return all.some((a, i) =>
    all.some(
      (b, j) => i < j && a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height,
    ),
  )
}

/** The tiles of a grid in rows: tiles that share their top. */
function rowsOf(grid: Grid): Rect[][] {
  const rows: Rect[][] = []
  for (const rect of rects(grid)) {
    const row = rows.at(-1)
    if (row?.[0]?.y === rect.y) row.push(rect)
    else rows.push([rect])
  }
  return rows
}

const right = (row: readonly Rect[]) => {
  const last = row.at(-1)
  return last ? last.x + last.width : 0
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
    expect(roomy).toMatchObject({ columns: 8, gap: 3, justified: true, sections: true })
    expect(roomy.cell * 8 + 7 * 3).toBeCloseTo(DESKTOP)
    expect(gridMetrics(DESKTOP, level(12))).toMatchObject({ gap: 1, justified: false, sections: true })
    expect(gridMetrics(DESKTOP, level(28))).toMatchObject({ justified: false, sections: false })
    expect(gridMetrics(PHONE, level(8))).toMatchObject({ gap: 3, justified: true })
    expect(gridMetrics(PHONE, 0).headingHeight).toBeLessThan(roomy.headingHeight)
  })

  it('leaves the headings the room larger text takes, and the photos their size', () => {
    const usual = gridMetrics(PHONE, 0)
    expect(gridMetrics(PHONE, 0, 2)).toEqual({ ...usual, headingHeight: 2 * usual.headingHeight })
  })
})

describe('wide screens', () => {
  const WIDE = 2300

  it('open at 12 columns in justified rows as high as the cells of a smaller screen', () => {
    const metrics = gridMetrics(WIDE, defaultLevel(WIDE))
    expect(metrics).toMatchObject({ columns: 12, gap: 3, justified: true })
    expect(metrics.cell * 12 + 11 * 3).toBeCloseTo(WIDE)
    const grid = gridLayout([{ month: '2024-06', aspects: aspects(1, 1) }], metrics)
    expect(rectOf(grid, 1)).toMatchObject({ height: metrics.cell, width: metrics.cell })
  })

  it('leave denser levels with small cells as square cells', () => {
    expect(gridMetrics(WIDE, level(18))).toMatchObject({ gap: 1, justified: false })
  })

  it('run the months on in square cells without headings, however large the cells', () => {
    expect(gridMetrics(5000, level(28))).toMatchObject({ gap: 3, justified: false, sections: false })
  })
})

describe('grid layout', () => {
  it('heads each month and lays its photos out in square cells below at dense levels, with room between months', () => {
    const metrics = gridMetrics(1000, level(12))
    const grid = gridLayout(
      [
        { month: '2024-06', aspects: aspects(...Array<number>(13).fill(1.5)) },
        { month: '2024-05', aspects: aspects(1.5, 0.75) },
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
        { month: '2024-06', aspects: 'g'.repeat(30) },
        { month: '2024-05', aspects: 'g'.repeat(3) },
      ],
      metrics,
    )
    const pitch = metrics.cell + metrics.gap
    expect(rectOf(grid, 30)).toMatchObject({ x: 2 * pitch, y: pitch })
    expect(grid.months[1]).toMatchObject({ top: pitch, rowsTop: pitch })
    expect(grid.height).toBeCloseTo(2 * pitch - metrics.gap)
  })
})

describe('justified rows', () => {
  const metrics = gridMetrics(DESKTOP, level(8))
  const month = (text: string, month = '2023-08') => gridLayout([{ month, aspects: text }], metrics)

  it('fill the width exactly in reading order without overlaps, every photo in its own shape', () => {
    const text = MIXED.repeat(3)
    const grid = month(text)
    const rows = rowsOf(grid)

    expect(rows.length).toBeGreaterThan(3)
    expect(overlaps(grid)).toBe(false)
    for (const row of rows.slice(0, -1)) expect(right(row)).toBeCloseTo(DESKTOP, 6)
    for (const [index, row] of rows.entries()) {
      expect(row[0]?.x).toBe(0)
      for (const [position, rect] of row.entries()) {
        expect(rect.height).toBe(row[0]?.height)
        if (position > 0) expect(rect.x).toBeCloseTo(right(row.slice(0, position)) + metrics.gap)
      }
      const above = rows[index - 1]?.[0]
      if (above) expect(row[0]?.y).toBeCloseTo(above.y + above.height + metrics.gap)
    }
    // The 4:3 photo keeps its shape, within a step of the summary's resolution.
    const fourThirds = rectOf(grid, 5)
    expect(fourThirds.width / fourThirds.height).toBeCloseTo(1.33, 1)
    const last = rows.at(-1)?.[0]
    expect(grid.months[0]?.bottom).toBeCloseTo((last?.y ?? 0) + (last?.height ?? 0))
  })

  it('keep their heights near the target of the level', () => {
    for (const row of rowsOf(month(MIXED.repeat(3))).slice(0, -1)) {
      expect(row[0]?.height).toBeGreaterThan(metrics.cell * 0.7)
      expect(row[0]?.height).toBeLessThan(metrics.cell * 1.4)
    }
  })

  it('leave the last row of a month at the target height instead of stretching it', () => {
    const grid = month(aspects(1.5, 1.5, 1.5, 1.5, 1.5, 1.5, 1.5))
    const last = rowsOf(grid).at(-1) ?? []

    expect(last[0]?.height).toBe(metrics.cell)
    expect(right(last)).toBeLessThan(DESKTOP - metrics.cell)
  })

  it('crop a panorama and a long screenshot to a shape that neither fills a row nor makes a sliver', () => {
    const grid = month(aspects(8, 0.1))
    const [panorama, screenshot] = rects(grid)

    expect((panorama?.width ?? 0) / (panorama?.height ?? 1)).toBeCloseTo(2.5)
    expect(panorama?.width).toBeLessThan(DESKTOP / 2)
    expect((screenshot?.width ?? 0) / (screenshot?.height ?? 1)).toBeCloseTo(0.5)
  })

  it('give a month of one photo a single tile at the target height and an empty month no room', () => {
    const grid = gridLayout(
      [
        { month: '2023-09', aspects: aspects(0.75) },
        { month: '2023-08', aspects: '' },
        { month: '2023-07', aspects: aspects(1) },
      ],
      metrics,
    )
    const [september, august, july] = grid.months

    expect(rectOf(grid, 0)).toMatchObject({ x: 0, y: metrics.headingHeight, height: metrics.cell })
    expect(rectOf(grid, 0).width).toBeCloseTo(metrics.cell * aspectOf(aspectCode(0.75)))
    expect(september?.bottom).toBe(metrics.headingHeight + metrics.cell)
    expect(august).toMatchObject({ first: 1, count: 0, bottom: august?.rowsTop })
    expect(rectOf(grid, 1).y).toBe(july?.rowsTop)
  })

  it('treat a character the grid does not know as a square', () => {
    expect(rectOf(month('*'), 0).width).toBe(metrics.cell)
  })

  it('come out the same for the same photos, and the same once the assets of a month load', () => {
    const ratios = [1.5, 0.75, 1, 1.7777777777777777, 0.5625, 1.3333333333333333, 4.2, 0.6666666666666666]
    const summary = aspects(...ratios)
    const loaded = ratios.map((ratio) => aspectCode(ratio)).join('')

    expect(loaded).toBe(summary)
    expect(month(loaded)).toEqual(month(summary))
  })

  it('lay a month out the same whatever other months there are', () => {
    const alone = month(MIXED)
    const after = gridLayout(
      [
        { month: '2023-09', aspects: aspects(1, 1, 1, 1) },
        { month: '2023-08', aspects: MIXED },
      ],
      metrics,
    )
    const shift = (after.months[1]?.rowsTop ?? 0) - (alone.months[0]?.rowsTop ?? 0)
    for (let index = 0; index < MIXED.length; index += 1) {
      expect(rectOf(after, index + 4)).toEqual({ ...rectOf(alone, index), y: rectOf(alone, index).y + shift })
    }
  })

  it('fill a phone too', () => {
    const phone = gridMetrics(PHONE, defaultLevel(PHONE))
    const grid = gridLayout([{ month: '2023-08', aspects: MIXED }], phone)

    expect(phone.justified).toBe(true)
    expect(overlaps(grid)).toBe(false)
    for (const row of rowsOf(grid).slice(0, -1)) expect(right(row)).toBeCloseTo(PHONE, 6)
  })
})

describe('finding tiles', () => {
  const metrics = gridMetrics(1000, level(12))
  const pitch = metrics.cell + metrics.gap
  const grid = gridLayout(
    [
      { month: '2024-06', aspects: 'g'.repeat(26) },
      { month: '2024-05', aspects: 'g'.repeat(5) },
      { month: '2024-04', aspects: 'g' },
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
    expect(neighbourOf(grid, -1, 'down')).toBeUndefined()
  })

  it('moves across months that run on in one grid', () => {
    const dense = gridLayout(
      [
        { month: '2024-06', aspects: 'g'.repeat(30) },
        { month: '2024-05', aspects: 'g'.repeat(40) },
      ],
      gridMetrics(1000, level(28)),
    )
    expect(neighbourOf(dense, 3, 'down')).toBe(31)
    expect(neighbourOf(dense, 31, 'up')).toBe(3)
  })
})

describe('finding tiles in justified rows', () => {
  const metrics = gridMetrics(1280, level(8))
  const grid = gridLayout(
    [
      { month: '2024-06', aspects: MIXED },
      { month: '2024-05', aspects: MIXED },
    ],
    metrics,
  )
  const rows = rowsOf(grid)
  /** The grid index of the first tile of each row. */
  const starts = rows.map((_, row) => rows.slice(0, row).reduce((sum, tiles) => sum + tiles.length, 0))

  it('moves down and up to the tile under the middle of the current one', () => {
    for (const [row, tiles] of rows.entries()) {
      for (const [position, rect] of tiles.entries()) {
        const index = (starts[row] ?? 0) + position
        const middle = rect.x + rect.width / 2
        for (const [direction, next] of [
          ['down', rows[row + 1]],
          ['up', rows[row - 1]],
        ] as const) {
          const found = neighbourOf(grid, index, direction)
          if (!next) {
            expect(found).toBeUndefined()
            continue
          }
          const target = rectOf(grid, found ?? -1)
          expect(target.y).toBe(next[0]?.y)
          if (next.some((tile) => tile.x <= middle && middle <= tile.x + tile.width)) {
            expect(target.x <= middle && middle <= target.x + target.width).toBe(true)
          }
        }
      }
    }
  })

  it('moves from the last row of a month to the first of the next and back', () => {
    const may = grid.months[1]
    const lastOfJune = (may?.first ?? 0) - 1
    const below = neighbourOf(grid, lastOfJune, 'down')
    expect(rectOf(grid, below ?? 0).y).toBe(may?.rowsTop)
    expect(neighbourOf(grid, may?.first ?? 0, 'up')).toBeDefined()
    expect(rectOf(grid, neighbourOf(grid, may?.first ?? 0, 'up') ?? 0).y).toBe(rectOf(grid, lastOfJune).y)
  })

  it('finds the tile under a point however wide its neighbours are', () => {
    for (let index = 0; index < grid.x.length; index += 1) {
      const rect = rectOf(grid, index)
      expect(tileAt(grid, rect.x + rect.width - 1, rect.y + 1)).toBe(index)
      expect(tileAt(grid, rect.x + 1, rect.y + rect.height - 1)).toBe(index)
    }
  })

  it('finds every tile that reaches into a range', () => {
    for (let index = 0; index < grid.x.length; index += 1) {
      const rect = rectOf(grid, index)
      const [from, to] = tilesIn(grid, rect.y + rect.height - 1, rect.y + rect.height)
      expect(from).toBeLessThanOrEqual(index)
      expect(to).toBeGreaterThan(index)
    }
  })
})
