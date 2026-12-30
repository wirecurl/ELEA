import type { BrushStroke, Mask, MaskCircle, MaskGradient, MaskPart } from '@/lib/api/schema.gen'
import { type MaskShape, shapeAt } from '@/lib/masks'
import type { Rect } from '@/lib/photo-edit'

import { MASK_SIDE } from './brightness'
import { type Cells, cellsOf, smooth } from './grid'

/*
 * How much of a mask is where, without its ranges. Why and how is told in the crate `elea-color` (`mask.rs`),
 * which this follows and whose `mask-cases.json` it is tested against.
 */

/** The least way over which a mask fades, in parts of the longer side: one cell. */
const SHARPEST = 1 / MASK_SIDE
/** How many masks share the four channels of a plane. */
export const PER_PLANE = 4

/** The masks of a photo, four in each plane, 0 to 255 a cell. */
export interface Coverage extends Cells {
  planes: Uint8Array<ArrayBuffer>[]
}

/** Of masks as {@link cellsOfMask} makes them. */
export function coverageOf(masks: readonly Uint8Array[], size: Cells): Coverage {
  const count = size.width * size.height
  const planes = Array.from({ length: Math.ceil(masks.length / PER_PLANE) }, () => new Uint8Array(PER_PLANE * count))
  for (const [index, cells] of masks.entries()) {
    const plane = planes[Math.floor(index / PER_PLANE)]
    for (let cell = 0; cell < count; cell += 1) plane[PER_PLANE * cell + (index % PER_PLANE)] = cells[cell]
  }
  return { ...size, planes }
}

/** How large the map of a mask is for a photo in `photo` pixels: it has no more cells than that. */
export const coverageSize = (photo: Cells): Cells => cellsOf(photo, MASK_SIDE)

/** How much of a mask is in each cell for a photo in `photo` pixels, 0 to 255. */
export function cellsOfMask(mask: Mask, photo: Cells): Uint8Array<ArrayBuffer> {
  const further = furtherOf(mask, photo)
  if (further.length === 0) return cellsOfShape(mask, photo)
  const cells = keptCells(mask, photo).slice()
  for (const part of further)
    for (let cell = 0; cell < cells.length; cell += 1) cells[cell] = joined(cells[cell], part, cell)
  return cells
}

function cellsOfShape(shape: MaskShape, photo: Cells): Uint8Array<ArrayBuffer> {
  const parts = partsOf(shape, photo)
  // A loop, as `Uint8Array.from` with a function takes a hundred times as long.
  const cells = new Uint8Array(parts.length)
  for (let cell = 0; cell < cells.length; cell += 1) cells[cell] = cellOf(parts[cell], shape)
  return cells
}

const cellOf = (part: number, { inverted }: MaskShape) => (inverted ? 1 - part : part) * 255 + 0.5

/** A part of a mask beside its own shape, with its cells alone. */
interface Further {
  cells: Uint8Array
  subtracts: boolean
}

const furtherOf = ({ parts = [] }: Mask, photo: Cells): Further[] =>
  parts.map((part) => ({ cells: keptCells(part, photo), subtracts: part.subtracts ?? false }))

/** The product of two cells, rounded. */
const times = (one: number, other: number) => Math.floor((one * other + 127) / 255)

/** What a mask has in a cell where it had `before`, with a further part. */
const joined = (before: number, { cells, subtracts }: Further, cell: number) =>
  subtracts ? times(before, 255 - cells[cell]) : 255 - times(255 - before, 255 - cells[cell])

/** The cells of the shapes of masks with several, the last ones first: while one is moved, the others stay. */
const keptShapes: { shape: string; cells: Uint8Array }[] = []
/** How many of them: those of a mask for the photo and for its small picture, and as many again. */
const MOST_SHAPES = 32

/** The cells of a shape; nobody may change them. */
function keptCells({ gradient, circle, strokes, inverted }: MaskShape, photo: Cells): Uint8Array {
  const shape = JSON.stringify([gradient, circle, strokes, inverted, photo.width, photo.height])
  const at = keptShapes.findIndex((each) => each.shape === shape)
  const [found] = at < 0 ? [] : keptShapes.splice(at, 1)
  const kept = found ?? { shape, cells: cellsOfShape({ gradient, circle, strokes, inverted }, photo) }
  keptShapes.unshift(kept)
  keptShapes.length = Math.min(keptShapes.length, MOST_SHAPES)
  return kept.cells
}

/** What strokes made of masks, the last ones first. */
const kept: { shape: string; strokes: string[]; parts: Float32Array }[] = []
/** How many of them: enough to paint in one mask, undo and go on. */
const MOST_KEPT = 4

/**
 * The same as parts of 1 before it is inverted; nobody may change them. All strokes of a mask can take seconds, so one
 * that is only added to those of a mask that was drawn last is laid over what is there.
 */
function partsOf({ gradient, circle, strokes = [] }: MaskShape, photo: Cells): Float32Array {
  const { width, height } = photo
  const shape = JSON.stringify([gradient, circle, width, height])
  const keys = strokes.map((stroke) => JSON.stringify(stroke))
  const last = kept
    .filter((each) => each.shape === shape && each.strokes.every((stroke, index) => stroke === keys[index]))
    .toSorted((a, b) => b.strokes.length - a.strokes.length)[0]
  if (last?.strokes.length === keys.length) return last.parts
  const grid = gridOf(photo)
  const parts = last ? last.parts.slice() : new Float32Array(grid.width * grid.height)
  if (!last && gradient) fill(parts, grid, along(gradient))
  else if (!last && circle) fill(parts, grid, inside(circle))
  for (const stroke of strokes.slice(last?.strokes.length ?? 0)) paint(parts, grid, stroke)
  if (keys.length > 0) kept.splice(0, kept.length, { shape, strokes: keys, parts }, ...kept.slice(0, MOST_KEPT - 1))
  return parts
}

function gridOf(photo: Cells): Grid {
  const { width, height } = coverageSize(photo)
  const long = Math.max(photo.width, photo.height)
  return { width, height, across: photo.width / long / width, down: photo.height / long / height }
}

/** A stroke of one shape of a mask while it is drawn, over what that has there already. */
export interface OpenStroke {
  /** Those of the mask with the stroke as it is so far. */
  cells: Uint8Array<ArrayBuffer>
  /** Goes on to a point, and tells where that changes the cells. */
  to: (point: number[]) => Rect
}

/** `index` is that of the shape among those of the mask. */
export function openStroke(mask: Mask, index: number, photo: Cells, brush: Omit<BrushStroke, 'points'>): OpenStroke {
  const shape: MaskPart = shapeAt(mask, index) ?? {}
  const before = partsOf(shape, photo)
  const cells = cellsOfMask(mask, photo)
  const under = index > 0 ? cellsOfMask({ ...mask, parts: mask.parts?.slice(0, index - 1) }, photo) : undefined
  const over = furtherOf({ parts: mask.parts?.slice(index) }, photo)
  const drawn = { cells: new Uint8Array(before.length), subtracts: shape.subtracts ?? false }
  const { width, height, across, down } = gridOf(photo)
  const { radius, softness, erases = false } = brush
  const covers = faded(softness, radius)
  const nearest = new Float32Array(before.length).fill(Infinity)
  let last: number[] | undefined
  return {
    cells,
    to: (point) => {
      const stretch = stretchesOf([last ?? point, point]).subarray(STRETCH)
      const span = (axis: 0 | 1, cell: number, most: number) => {
        const [one, other] = [point[axis], (last ?? point)[axis]]
        const first = Math.floor((Math.min(one, other) - radius) / cell)
        const end = Math.ceil((Math.max(one, other) + radius) / cell)
        return [Math.min(Math.max(first, 0), most), Math.min(Math.max(end, 0), most)]
      }
      const [[left, right], [top, bottom]] = [span(0, across, width), span(1, down, height)]
      last = point
      for (let row = top; row < bottom; row += 1) {
        for (let column = left; column < right; column += 1) {
          const cell = row * width + column
          const off = offStretch(stretch, 0, (column + 0.5) * across, (row + 0.5) * down)
          if (off >= nearest[cell] || off >= radius * radius) continue
          nearest[cell] = off
          drawn.cells[cell] = cellOf(laid(before[cell], covers(Math.sqrt(off) / radius), erases), shape)
          const joinedSoFar = under ? joined(under[cell], drawn, cell) : drawn.cells[cell]
          cells[cell] = over.reduce((all, part) => joined(all, part, cell), joinedSoFar)
        }
      }
      return { left, top, width: right - left, height: bottom - top }
    },
  }
}

/** What becomes of a part of a mask where a stroke covers so much. */
const laid = (part: number, more: number, erases: boolean) => (erases ? part * (1 - more) : part + more * (1 - part))

/** Cells and how large each is in parts of the longer side. */
interface Grid extends Cells {
  across: number
  down: number
}

function fill(parts: Float32Array, { width, height, across, down }: Grid, at: (x: number, y: number) => number): void {
  let cell = 0
  for (let row = 0; row < height; row += 1) {
    for (let column = 0; column < width; column += 1) {
      parts[cell] = at((column + 0.5) * across, (row + 0.5) * down)
      cell += 1
    }
  }
}

function along({ from: [fromX, fromY], to: [toX, toY] }: MaskGradient) {
  const [wayX, wayY] = [toX - fromX, toY - fromY]
  const length = wayX * wayX + wayY * wayY
  return (x: number, y: number) => 1 - smooth(((x - fromX) * wayX + (y - fromY) * wayY) / length)
}

function inside({ centre: [middleX, middleY], radii: [wide, high], angle = 0, feather }: MaskCircle) {
  const turned = (angle * Math.PI) / 180
  const [sin, cos] = [Math.sin(turned), Math.cos(turned)]
  const fades = faded(feather, Math.min(wide, high))
  return (x: number, y: number) => {
    const [right, below] = [x - middleX, y - middleY]
    const [along, beside] = [(right * cos + below * sin) / wide, (below * cos - right * sin) / high]
    return fades(Math.sqrt(along * along + beside * beside))
  }
}

/** What a round thing of this radius has so many radii from its middle, that fades on `soft` percent of them. */
function faded(soft: number, radius: number) {
  const width = Math.min(Math.max(soft / 100, SHARPEST / radius), 1)
  return (off: number) => 1 - smooth((off - 1 + width) / width)
}

/** For so many pairs of a cell and a stretch of a stroke it is not worth dividing a block any further. */
const FEW_PAIRS = 4096

/** The numbers of a stretch from one point of a stroke to the next: where it begins, its way and the square of its length. */
const STRETCH = 5

/** The square of how far a place is from the stretch whose numbers begin at `at`. */
function offStretch(stretches: Float64Array, at: number, x: number, y: number): number {
  const right = x - stretches[at]
  const below = y - stretches[at + 1]
  const wayX = stretches[at + 2]
  const wayY = stretches[at + 3]
  const length = stretches[at + 4]
  const part = length > 0 ? Math.min(Math.max((right * wayX + below * wayY) / length, 0), 1) : 0
  const offX = right - part * wayX
  const offY = below - part * wayY
  return offX * offX + offY * offY
}

function stretchesOf(points: BrushStroke['points']): Float64Array {
  const stretches = new Float64Array(STRETCH * points.length)
  for (const [index, [x, y]] of points.entries()) {
    // The first one is the first point alone.
    const [fromX, fromY] = points[Math.max(index - 1, 0)]
    const [wayX, wayY] = [x - fromX, y - fromY]
    stretches.set([fromX, fromY, wayX, wayY, wayX * wayX + wayY * wayY], STRETCH * index)
  }
  return stretches
}

/**
 * Lays a stroke over what is there. It goes by ever smaller blocks of cells, each of which looks only at the stretches
 * that can be the nearest one of any of its cells: all cells looking at all of a long stroke would take seconds.
 */
function paint(parts: Float32Array, { width, height, across, down }: Grid, stroke: BrushStroke): void {
  const { radius, softness, erases = false, points } = stroke
  const stretches = stretchesOf(points)
  const brush = faded(softness, radius)

  const block = (left: number, top: number, side: number, near: Int32Array) => {
    const right = Math.min(left + side, width)
    const bottom = Math.min(top + side, height)
    if (left >= right || top >= bottom) return
    const middleX = ((left + right) / 2) * across
    const middleY = ((top + bottom) / 2) * down
    const reach = Math.hypot((right - left) * across, (bottom - top) * down) / 2
    const far = new Float64Array(near.length)
    let least = Infinity
    for (let index = 0; index < near.length; index += 1) {
      far[index] = Math.sqrt(offStretch(stretches, near[index], middleX, middleY))
      least = Math.min(least, far[index])
    }
    if (least > radius + reach) return
    // No cell is further than `reach` from the middle, so what is further there by twice that is so everywhere.
    const kept = near.filter((_, index) => far[index] <= least + 2 * reach + 1e-9)
    if (side > 1 && side * side * kept.length > FEW_PAIRS) {
      const half = side / 2
      block(left, top, half, kept)
      block(left + half, top, half, kept)
      block(left, top + half, half, kept)
      block(left + half, top + half, half, kept)
      return
    }
    for (let row = top; row < bottom; row += 1) {
      const y = (row + 0.5) * down
      for (let column = left; column < right; column += 1) {
        const x = (column + 0.5) * across
        let nearest = Infinity
        for (let index = 0; index < kept.length; index += 1) {
          nearest = Math.min(nearest, offStretch(stretches, kept[index], x, y))
        }
        if (nearest >= radius * radius) continue
        const cell = row * width + column
        parts[cell] = laid(parts[cell], brush(Math.sqrt(nearest) / radius), erases)
      }
    }
  }
  block(
    0,
    0,
    MASK_SIDE,
    Int32Array.from(points, (_, index) => STRETCH * index),
  )
}
