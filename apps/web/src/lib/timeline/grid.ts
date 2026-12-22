import { aspectOf } from './aspects'
import { type Direction, justifiedRows, tileAspect } from './layout'

/** Columns of the zoom levels, from the largest tiles to the densest overview. */
const LEVELS = [2, 3, 5, 8, 12, 18, 28, 44] as const
/** Up to this many columns each month is laid out in justified rows, its photos in their own shapes. */
const JUSTIFIED_UP_TO = 8
/** Cells at least this wide make justified rows at any level, as on a wide screen that opens at 12 columns. */
const JUSTIFIED_FROM_CELL = 150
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
  /** The side of a square cell; the height justified rows aim for. */
  cell: number
  gap: number
  /** Whether months are laid out in justified rows; denser levels are square cells. */
  justified: boolean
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

/** The space between photos at roomy levels; denser levels leave a hairline. */
const ROOMY_GAP = 3

/** Whether a level is roomy enough for justified rows; denser ones are square cells. */
const roomyAt = (width: number, columns: number) =>
  columns <= JUSTIFIED_UP_TO || cellOf(width, columns, ROOMY_GAP) >= JUSTIFIED_FROM_CELL

const gapOf = (width: number, columns: number) => (roomyAt(width, columns) ? ROOMY_GAP : 1)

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
  const sections = columns <= SECTIONS_UP_TO
  return {
    width,
    columns,
    cell: Math.max(1, cellOf(width, columns, gap)),
    gap,
    // Without headings the months run on in one grid of cells.
    justified: sections && roomyAt(width, columns),
    sections,
    headingHeight: narrow ? 52 : 68,
    monthGap: narrow ? 16 : 24,
  }
}

/** A month as the grid lays it out: one character per asset, as `TimelineBucket.aspects` has them. */
export interface GridSection {
  month: string
  aspects: string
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

/**
 * Where every asset sits at one width and zoom level, from the aspect ratios of the bucket summaries alone, so it does
 * not move as assets load.
 */
export interface Grid {
  metrics: GridMetrics
  height: number
  /** The height of the tallest row. */
  tallest: number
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

export function gridLayout(sections: readonly GridSection[], metrics: GridMetrics): Grid {
  const total = sections.reduce((sum, section) => sum + section.aspects.length, 0)
  const grid: Grid = {
    metrics,
    height: 0,
    tallest: metrics.cell,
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
  sections.forEach(({ month, aspects }, index) => {
    const count = aspects.length
    let top: number
    if (metrics.sections) {
      top = index === 0 ? 0 : y + metrics.monthGap
      const rowsTop = top + metrics.headingHeight
      y = metrics.justified
        ? placeJustified(grid, aspects, first, rowsTop, metrics)
        : rowsTop + Math.max(0, placeRows(grid, first, count, 0, rowsTop, metrics) * pitch - metrics.gap)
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

/** Places a month in justified rows from `top`, from its characters in `TimelineBucket.aspects`; returns its bottom. */
function placeJustified(grid: Grid, aspects: string, first: number, top: number, metrics: GridMetrics) {
  const { width, cell, gap } = metrics
  const ratios = Array.from(aspects, aspectOf)
  let y = top
  let start = 0
  for (const { end, height } of justifiedRows(ratios, { width, rowHeight: cell, gap })) {
    let x = 0
    for (let local = start; local < end; local += 1) {
      const index = first + local
      const tileWidth = tileAspect(ratios[local] ?? 1) * height
      grid.x[index] = x
      grid.y[index] = y
      grid.w[index] = tileWidth
      grid.h[index] = height
      x += tileWidth + gap
    }
    grid.tallest = Math.max(grid.tallest, height)
    y += height + gap
    start = end
  }
  return start === 0 ? top : y - gap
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
  const from = firstStartingAt(grid, top - grid.tallest)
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

/** Of the tiles `[from, to)` that cover height `y`, the one nearest across to `x`; `undefined` without any. */
function tileAcross(grid: Grid, y: number, x: number, from: number, to: number): number | undefined {
  let best: number | undefined
  let bestDistance = Number.POSITIVE_INFINITY
  for (let index = Math.max(0, from); index < Math.min(tileCount(grid), to); index += 1) {
    const rect = rectOf(grid, index)
    if (rect.y > y || rect.y + rect.height < y) continue
    const distance = Math.max(rect.x - x, x - rect.x - rect.width, 0)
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
 * tile of the row above or below that lies under the middle of this one, or is nearest to it. `undefined` at the ends.
 */
export function neighbourOf(grid: Grid, index: number, direction: Direction): number | undefined {
  const total = tileCount(grid)
  if (index < 0 || index >= total) return undefined
  if (direction === 'left') return index > 0 ? index - 1 : undefined
  if (direction === 'right') return index + 1 < total ? index + 1 : undefined
  // Rows run in reading order and the tiles of a row share their top, across months too.
  const top = grid.y[index] ?? 0
  const middle = centre(rectOf(grid, index))
  if (direction === 'down') {
    let start = index + 1
    while (start < total && (grid.y[start] ?? 0) <= top) start += 1
    const rowTop = grid.y[start]
    if (rowTop === undefined) return undefined
    let end = start
    while (end < total && grid.y[end] === rowTop) end += 1
    return tileAcross(grid, rowTop, middle, start, end)
  }
  let last = index - 1
  while (last >= 0 && (grid.y[last] ?? 0) >= top) last -= 1
  const rowTop = grid.y[last]
  if (rowTop === undefined) return undefined
  let start = last
  while (start > 0 && grid.y[start - 1] === rowTop) start -= 1
  return tileAcross(grid, rowTop, middle, start, last + 1)
}
