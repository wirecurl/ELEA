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

/** Lays a stroke over what is there. */
function paint(parts: Float32Array, { width, height, across, down }: Grid, stroke: BrushStroke): void {
  const { radius, softness, erases = false, points } = stroke
  /** The cells whose middle is within the radius of a stretch from one end to the other. */
  const reached = (from: number, to: number, cell: number, cells: number) =>
    [
      Math.max(Math.ceil((Math.min(from, to) - radius) / cell - 0.5), 0),
      Math.min(Math.floor((Math.max(from, to) + radius) / cell + 0.5), cells),
    ] as const
  const nearest = new Float32Array(parts.length).fill(Infinity)
  for (const [index, [toX, toY]] of points.entries()) {
    const [fromX, fromY] = points[Math.max(index - 1, 0)]
    const [wayX, wayY] = [toX - fromX, toY - fromY]
    const length = wayX * wayX + wayY * wayY
    const [left, right] = reached(fromX, toX, across, width)
    const [top, bottom] = reached(fromY, toY, down, height)
    for (let row = top; row < bottom; row += 1) {
      const y = (row + 0.5) * down - fromY
      for (let column = left; column < right; column += 1) {
        const x = (column + 0.5) * across - fromX
        const part = length > 0 ? Math.min(Math.max((x * wayX + y * wayY) / length, 0), 1) : 0
        const [offX, offY] = [x - part * wayX, y - part * wayY]
        const cell = row * width + column
        nearest[cell] = Math.min(nearest[cell], offX * offX + offY * offY)
      }
    }
  }
  const brush = faded(softness, radius)
  for (let cell = 0; cell < parts.length; cell += 1) {
    if (nearest[cell] >= radius * radius) continue
    const more = brush(Math.sqrt(nearest[cell]) / radius)
    parts[cell] = erases ? parts[cell] * (1 - more) : parts[cell] + more * (1 - parts[cell])
  }
}
