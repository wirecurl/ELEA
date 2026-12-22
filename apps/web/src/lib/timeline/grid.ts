import type { TimelineAsset } from '@/lib/api/schema.gen'

import type { Direction } from './layout'

/** Columns of the zoom levels, from the largest tiles to the densest overview. */
const LEVELS = [2, 3, 5, 8, 12, 18, 28, 44] as const
/** Up to this many columns each month is a mosaic in which some photos span two cells. */
const MOSAIC_UP_TO = 8
/** Cells at least this wide make a mosaic at any level, as on a wide screen that opens at 12 columns. */
const MOSAIC_FROM_CELL = 150
/** Denser levels show the library as one grid without month headings. */
const SECTIONS_UP_TO = 18
/** A level is offered only while its cells are at least this many pixels wide. */
const MIN_CELL = 12
/** Below this width the grid is laid out for a phone. */
const NARROW = 640

/** Sizes of the grid at one width and zoom level, in CSS pixels. */
export interface GridMetrics {
  width: number
  columns: number
  cell: number
  gap: number
  mosaic: boolean
  /** Whether months have headings; the densest levels run on without them. */
  sections: boolean
  /** A month's heading, above its photos. */
  headingHeight: number
  /** The space between the last photos of a month and the next heading. */
  monthGap: number
}

const columnsOf = (level: number) => LEVELS[Math.min(Math.max(level, 0), LEVELS.length - 1)] ?? LEVELS[0]

function cellOf(width: number, columns: number, gap: number) {
  return (width - gap * (columns - 1)) / columns
}

/** The space between photos in a mosaic; denser levels leave a hairline. */
const MOSAIC_GAP = 3

/** Whether a level lays months out as a mosaic; denser ones are plain rows. */
const mosaicAt = (width: number, columns: number) =>
  columns <= MOSAIC_UP_TO || cellOf(width, columns, MOSAIC_GAP) >= MOSAIC_FROM_CELL

const gapOf = (width: number, columns: number) => (mosaicAt(width, columns) ? MOSAIC_GAP : 1)

/** How many zoom levels a grid this wide offers; the densest ones would leave cells too small to see. */
export function levelCount(width: number): number {
  let count = 1
  while (count < LEVELS.length && cellOf(width, columnsOf(count), gapOf(width, columnsOf(count))) >= MIN_CELL)
    count += 1
  return count
}

/** The level a grid this wide opens at: cells of about 110 pixels on a phone and 190 on larger screens. */
export function defaultLevel(width: number): number {
  const target = width < NARROW ? 110 : 190
  let best = 0
  for (let level = 0; level < levelCount(width); level += 1) {
    const cell = cellOf(width, columnsOf(level), gapOf(width, columnsOf(level)))
    const bestCell = cellOf(width, columnsOf(best), gapOf(width, columnsOf(best)))
    if (Math.abs(cell - target) < Math.abs(bestCell - target)) best = level
  }
  return best
}

export function gridMetrics(width: number, level: number): GridMetrics {
  const columns = columnsOf(level)
  const gap = gapOf(width, columns)
  const narrow = width < NARROW
  return {
    width,
    columns,
    cell: Math.max(1, cellOf(width, columns, gap)),
    gap,
    mosaic: mosaicAt(width, columns),
    sections: columns <= SECTIONS_UP_TO,
    headingHeight: narrow ? 52 : 68,
    monthGap: narrow ? 16 : 24,
  }
}

/** A month as the grid lays it out: one letter per asset, as `TimelineBucket.shapes` has them. */
export interface GridSection {
  month: string
  shapes: string
}

/** Where a month sits in the grid. */
export interface GridMonth {
  month: string
  /** The index of its first asset in the whole grid. */
  first: number
  count: number
  /** The top of its heading, or of its first photos without headings. */
  top: number
  /** The top of its first photos. */
  rowsTop: number
  /** The bottom of its last photos. */
  bottom: number
}

/** Where every asset sits at one width and zoom level, from the shapes alone, so it does not move as assets load. */
export interface Grid {
  metrics: GridMetrics
  height: number
  months: GridMonth[]
  /** Per asset, in grid order: where its tile starts and how large it is. */
  x: Float64Array
  y: Float64Array
  w: Float64Array
  h: Float64Array
}

export interface Rect {
  x: number
  y: number
  width: number
  height: number
}

/** The letter of an asset in `TimelineBucket.shapes`; the server derives it the same way. */
export function shapeOf({ aspectRatio, favourite }: Pick<TimelineAsset, 'aspectRatio' | 'favourite'>): string {
  const shape = aspectRatio > 1.25 ? 'l' : aspectRatio < 0.8 ? 'p' : 's'
  return favourite ? shape.toUpperCase() : shape
}

export function gridLayout(sections: readonly GridSection[], metrics: GridMetrics): Grid {
  const total = sections.reduce((sum, section) => sum + section.shapes.length, 0)
  const grid: Grid = {
    metrics,
    height: 0,
    months: [],
    x: new Float64Array(total),
    y: new Float64Array(total),
    w: new Float64Array(total),
    h: new Float64Array(total),
  }
  const pitch = metrics.cell + metrics.gap
  let y = 0
  let first = 0
  // Without headings the months run on in one grid, each starting in the cell after the last one's.
  let slot = 0
  sections.forEach(({ month, shapes }, index) => {
    const count = shapes.length
    let top: number
    if (metrics.sections) {
      top = index === 0 ? 0 : y + metrics.monthGap
      const rowsTop = top + metrics.headingHeight
      const rows = metrics.mosaic
        ? placeMosaic(grid, month, shapes, first, rowsTop, metrics)
        : placeRows(grid, first, count, 0, rowsTop, metrics)
      y = rowsTop + Math.max(0, rows * pitch - metrics.gap)
      grid.months.push({ month, first, count, top, rowsTop, bottom: y })
    } else {
      top = Math.floor(slot / metrics.columns) * pitch
      placeRows(grid, first, count, slot, 0, metrics)
      slot += count
      y = Math.ceil(slot / metrics.columns) * pitch - metrics.gap
      grid.months.push({ month, first, count, top, rowsTop: top, bottom: y })
    }
    first += count
  })
  grid.height = Math.max(0, y)
  return grid
}

/** Places `count` tiles in plain rows from cell `slot` on, counting rows from `top`; returns the rows begun. */
function placeRows(grid: Grid, first: number, count: number, slot: number, top: number, metrics: GridMetrics) {
  const { columns, cell, gap } = metrics
  const pitch = cell + gap
  for (let local = 0; local < count; local += 1) {
    const at = slot + local
    const index = first + local
    grid.x[index] = (at % columns) * pitch
    grid.y[index] = top + Math.floor(at / columns) * pitch
    grid.w[index] = cell
    grid.h[index] = cell
  }
  return count === 0 ? 0 : Math.floor((slot + count - 1) / columns) + 1
}

/** A number in [0, 1) that stays the same for an asset of a month at every level and in every session. */
function chance(seed: number, local: number, salt: number) {
  let value = (Math.imul(local + 1, 2654435761) ^ seed ^ Math.imul(salt, 40503)) >>> 0
  value = Math.imul(value ^ (value >>> 15), 2246822519) >>> 0
  value = Math.imul(value ^ (value >>> 13), 3266489917) >>> 0
  return ((value ^ (value >>> 16)) >>> 8) / 2 ** 24
}

function seedOf(month: string) {
  let seed = 2166136261
  for (let index = 0; index < month.length; index += 1) seed = Math.imul(seed ^ month.charCodeAt(index), 16777619)
  return seed >>> 0
}

interface Span {
  w: number
  h: number
}

/**
 * Places a month as a mosaic, as the desktop app does: each tile goes into the first free cell, so the mosaic reads
 * in order; some span two cells, and a span that does not fit there shrinks rather than leaving a hole. Returns the
 * rows it fills.
 */
function placeMosaic(grid: Grid, month: string, shapes: string, first: number, top: number, metrics: GridMetrics) {
  const { columns, cell, gap } = metrics
  const pitch = cell + gap
  const seed = seedOf(month)
  const count = shapes.length
  let lastFeature = -100
  const spanFor = (local: number): Span => {
    const shape = shapes[local] ?? 's'
    const favourite = shape !== shape.toLowerCase()
    const roomy = columns >= 3 && count >= 4 && local - lastFeature >= 5
    if (roomy && ((local === 0 && chance(seed, local, 1) < 0.65) || favourite || chance(seed, local, 2) < 0.07)) {
      lastFeature = local
      return { w: 2, h: 2 }
    }
    const lower = shape.toLowerCase()
    if (lower === 'l' && chance(seed, local, 3) < 0.3) return { w: Math.min(2, columns), h: 1 }
    if (lower === 'p' && columns >= 3 && count >= 3 && chance(seed, local, 4) < 0.2) return { w: 1, h: 2 }
    return { w: 1, h: 1 }
  }

  const cells: boolean[][] = []
  const ensure = (rows: number) => {
    while (cells.length < rows) cells.push(Array.from({ length: columns }, () => false))
  }
  const fits = (row: number, column: number, span: Span) => {
    if (column + span.w > columns) return false
    ensure(row + span.h)
    for (let r = row; r < row + span.h; r += 1) {
      for (let c = column; c < column + span.w; c += 1) if (cells[r]?.[c]) return false
    }
    return true
  }
  let row = 0
  let column = 0
  for (let local = 0; local < count; local += 1) {
    for (;;) {
      ensure(row + 1)
      if (column === columns) {
        row += 1
        column = 0
      } else if (cells[row]?.[column]) {
        column += 1
      } else {
        break
      }
    }
    let span = spanFor(local)
    if (!fits(row, column, span)) span = { w: span.w, h: 1 }
    if (!fits(row, column, span)) span = { w: 1, h: span.h }
    if (!fits(row, column, span)) span = { w: 1, h: 1 }
    for (let r = row; r < row + span.h; r += 1) {
      const cellsOfRow = cells[r]
      if (cellsOfRow) for (let c = column; c < column + span.w; c += 1) cellsOfRow[c] = true
    }
    const index = first + local
    grid.x[index] = column * pitch
    grid.y[index] = top + row * pitch
    grid.w[index] = span.w * cell + (span.w - 1) * gap
    grid.h[index] = span.h * cell + (span.h - 1) * gap
  }
  while (cells.length > 0 && !cells.at(-1)?.some(Boolean)) cells.pop()
  return cells.length
}

export function rectOf(grid: Grid, index: number): Rect {
  return {
    x: grid.x[index] ?? 0,
    y: grid.y[index] ?? 0,
    width: grid.w[index] ?? 0,
    height: grid.h[index] ?? 0,
  }
}

const tileCount = (grid: Grid) => grid.x.length

/** The first index whose tile starts at or below `y`; tiles start in reading order, so their tops only grow. */
function firstStartingAt(grid: Grid, y: number) {
  let low = 0
  let high = tileCount(grid)
  while (low < high) {
    const middle = (low + high) >> 1
    if ((grid.y[middle] ?? 0) < y) low = middle + 1
    else high = middle
  }
  return low
}

/** The tiles that reach into `[top, bottom]`, as indices `[from, to)`, with a few around them. */
export function tilesIn(grid: Grid, top: number, bottom: number): [number, number] {
  // A tile may reach two cells down from where it starts.
  const from = firstStartingAt(grid, top - 2 * (grid.metrics.cell + grid.metrics.gap))
  const to = firstStartingAt(grid, bottom + 1)
  return [from, Math.max(from, to)]
}

/** The months that reach into `[top, bottom]`, as indices `[from, to)`. */
export function monthsIn(grid: Grid, top: number, bottom: number): [number, number] {
  const { months } = grid
  let low = 0
  let high = months.length
  while (low < high) {
    const middle = (low + high) >> 1
    if ((months[middle]?.bottom ?? 0) < top) low = middle + 1
    else high = middle
  }
  let to = low
  while (to < months.length && (months[to]?.top ?? 0) <= bottom) to += 1
  return [low, to]
}

/** The month whose photos have reached `y`: the last one whose first photos start at or above it; -1 above all. */
export function monthAt(grid: Grid, y: number): number {
  const { months } = grid
  let low = 0
  let high = months.length
  while (low < high) {
    const middle = (low + high) >> 1
    if ((months[middle]?.rowsTop ?? 0) <= y) low = middle + 1
    else high = middle
  }
  return low - 1
}

/** The month of the asset at `index`. */
export function monthOfIndex(grid: Grid, index: number): number {
  const { months } = grid
  let low = 0
  let high = months.length
  while (low < high) {
    const middle = (low + high) >> 1
    if ((months[middle]?.first ?? 0) <= index) low = middle + 1
    else high = middle
  }
  return low - 1
}

const centre = (rect: Rect) => rect.x + rect.width / 2

/** The tiles around `near` that cover height `y`, nearest across to `x` first; `undefined` without any. */
function tileAcross(grid: Grid, y: number, x: number, from: number, to: number): number | undefined {
  let best: number | undefined
  let bestDistance = Number.POSITIVE_INFINITY
  for (let index = Math.max(0, from); index < Math.min(tileCount(grid), to); index += 1) {
    const rect = rectOf(grid, index)
    if (rect.y > y || rect.y + rect.height < y) continue
    const distance = Math.abs(centre(rect) - x)
    if (distance < bestDistance) {
      best = index
      bestDistance = distance
    }
  }
  return best
}

/** The tile at a point in the grid, or the one nearest to it. */
export function tileAt(grid: Grid, x: number, y: number): number | undefined {
  if (tileCount(grid) === 0) return undefined
  const [from, to] = tilesIn(grid, y, y)
  const hit = tileAcross(grid, y, x, from, to)
  if (hit !== undefined) return hit
  // Over a heading or a gap: the nearest tile below, else the last one above.
  const below = firstStartingAt(grid, y)
  return below < tileCount(grid) ? below : tileCount(grid) - 1
}

/**
 * The tile an arrow key moves to from `index`: along the reading order for left and right, for up and down to the
 * tile of the row above or below whose middle is nearest across. `undefined` at the ends.
 */
export function neighbourOf(grid: Grid, index: number, direction: Direction): number | undefined {
  const total = tileCount(grid)
  if (index < 0 || index >= total) return undefined
  if (direction === 'left') return index > 0 ? index - 1 : undefined
  if (direction === 'right') return index + 1 < total ? index + 1 : undefined
  const rect = rectOf(grid, index)
  const { gap, columns } = grid.metrics
  const reach = 4 * columns
  const month = monthOfIndex(grid, index)
  if (direction === 'down') {
    const y = rect.y + rect.height + gap + 0.5
    const found = tileAcross(grid, y, centre(rect), index - reach, index + reach)
    if (found !== undefined && found !== index) return found
    const next = grid.months[month + 1]
    if (!next || next.count === 0) return undefined
    return tileAcross(grid, next.rowsTop + 0.5, centre(rect), next.first, next.first + reach)
  }
  const y = rect.y - gap - 0.5
  const found = tileAcross(grid, y, centre(rect), index - reach, index + 1)
  if (found !== undefined && found !== index) return found
  const previous = grid.months[month - 1]
  if (!previous || previous.count === 0) return undefined
  const end = previous.first + previous.count
  return tileAcross(grid, previous.bottom - 0.5, centre(rect), end - reach, end)
}
