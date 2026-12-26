import type { BrushStroke, Mask, MaskCircle, MaskGradient } from '@/lib/api/schema.gen'

import { MASK_SIDE } from './brightness'
import { type Cells, cellsOf, smooth } from './grid'

/*
 * How much of a mask is where, without its brightness range. Why and how is told in the crate `elea-color` (`mask.rs`),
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
  const { width, height } = coverageSize(photo)
  const long = Math.max(photo.width, photo.height)
  const grid = { width, height, across: photo.width / long / width, down: photo.height / long / height }
  const parts = new Float32Array(width * height)
  if (mask.gradient) fill(parts, grid, along(mask.gradient))
  else if (mask.circle) fill(parts, grid, inside(mask.circle))
  for (const stroke of mask.strokes ?? []) paint(parts, grid, stroke)
  // A loop, as `Uint8Array.from` with a function takes a hundred times as long.
  const cells = new Uint8Array(parts.length)
  for (let cell = 0; cell < cells.length; cell += 1) {
    cells[cell] = (mask.inverted ? 1 - parts[cell] : parts[cell]) * 255 + 0.5
  }
  return cells
}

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
        const more = brush(Math.sqrt(nearest) / radius)
        parts[cell] = erases ? parts[cell] * (1 - more) : parts[cell] + more * (1 - parts[cell])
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
