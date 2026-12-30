import type { BrushStroke, Mask, MaskPart } from './api/schema.gen'
import { BRUSH_RADII, isAround, MAX_POINTS, MAX_STROKES, type MaskShape, shapesOf } from './masks'

/*
 * Strokes of a brush as they are drawn: how large the brush is on the screen, and the few points of what a pointer did
 * that tell where it went.
 */

export interface Brush {
  /** From 1 to 100. */
  size: number
  softness: number
  erases: boolean
}

export const NEW_BRUSH: Brush = { size: 50, softness: 50, erases: false }
export const BRUSH_SIZES = [1, 100] as const

/** The radius of the smallest and the largest brush in pixels of the screen. */
const RADII = [2, 200]

/** Each step is the same part larger than the one before. */
const radiusOf = ({ size }: Brush) => RADII[0] * (RADII[1] / RADII[0]) ** (size / BRUSH_SIZES[1])

/** The radius of a brush in parts of the longer side of a photo, which is `long` pixels of the screen there. */
export const radiusOn = (brush: Brush, long: number): number =>
  Math.min(Math.max(radiusOf(brush) / long, BRUSH_RADII[0]), BRUSH_RADII[1])

/** Whether a stroke takes from a shape: an inverted one grows where it shows by what is taken from it. */
export const erasesShape = (brush: Brush, shape: MaskPart): boolean => brush.erases !== isAround(shape)

/** Whether a shape of one of `masks` takes another stroke, and how many points that may have. */
export function roomIn(masks: readonly Mask[], shape: MaskShape | undefined): number {
  if ((shape?.strokes?.length ?? 0) >= MAX_STROKES) return 0
  const points = shapesOf(masks)
    .flatMap(({ strokes = [] }) => strokes)
    .reduce((sum, stroke) => sum + stroke.points.length, 0)
  return MAX_POINTS - points
}

/** How far a stroke may run beside where the pointer went, in parts of its radius, and at least in the longer side. */
const LOOSE = 0.03
const FINE = 0.0003
/** The digits after the point: a tenth of a pixel of a photo of 100 megapixels. */
const DIGITS = 1e5

/** The stroke that goes where the pointer went, in no more than `most` points. */
export function strokeAlong(path: readonly number[][], brush: Omit<BrushStroke, 'points'>, most: number): BrushStroke {
  let loose = Math.max(brush.radius * LOOSE, FINE)
  let points = simplified(path, loose)
  while (points.length > Math.max(most, 2)) {
    loose *= 1.5
    points = simplified(path, loose)
  }
  return {
    ...brush,
    points: points.slice(0, most).map((point) => point.map((value) => Math.round(value * DIGITS) / DIGITS)),
  }
}

/** Without the points that lie so close to the line between those around them. */
function simplified(path: readonly number[][], loose: number): number[][] {
  const kept = new Set([0, path.length - 1])
  const open = [[0, path.length - 1]]
  for (let span = open.pop(); span; span = open.pop()) {
    const [first, last] = span
    let [furthest, distance] = [first, loose]
    for (let index = first + 1; index < last; index += 1) {
      const off = offLine(path[index], path[first], path[last])
      if (off > distance) [furthest, distance] = [index, off]
    }
    if (furthest === first) continue
    kept.add(furthest)
    open.push([first, furthest], [furthest, last])
  }
  const points = path.filter((_, index) => kept.has(index))
  // Of a dab, one is enough.
  const [start, end] = points
  return points.length === 2 && Math.hypot(end[0] - start[0], end[1] - start[1]) <= loose ? [start] : points
}

type Place = readonly number[]

/** How far a point is from the stretch between two others. */
export function offLine([x, y]: Place, [fromX, fromY]: Place, [toX, toY]: Place): number {
  const [wayX, wayY] = [toX - fromX, toY - fromY]
  const length = wayX * wayX + wayY * wayY
  const part = length === 0 ? 0 : Math.min(Math.max(((x - fromX) * wayX + (y - fromY) * wayY) / length, 0), 1)
  return Math.hypot(x - fromX - part * wayX, y - fromY - part * wayY)
}
