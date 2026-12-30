import type { MaskCircle } from '@/lib/api/schema.gen'

import { CIRCLE_RADII, type MaskShape, MIN_GRADIENT, REACH } from './masks'
import { cropOf, type Draft, lyingOf, type Size, wayBackOf } from './photo-edit'
import { enlargement, type Point, pointOf } from './projection'

/*
 * The shapes of masks as they are drawn over a photo. A mask lies in the photo as its file is, in parts of its longer
 * side; the user sees and moves it in the frame of the crop, which is turned, straightened and tilted against that.
 */

const limited = (value: number, least: number, most: number) => Math.min(Math.max(value, least), most)
const within = (value: number) => limited(value, -REACH, REACH)

/** Leads from a place of a mask to the frame of the crop, in pixels of the photo, and back. */
export interface MaskMap {
  toFrame: (place: readonly number[]) => Point
  toPhoto: (point: Point) => number[]
  /** How much larger than in the photo things are at a point of the frame, in pixels per longer side. */
  scaleAt: (point: Point) => number
}

export function maskMap(draft: Draft, size: Size): MaskMap {
  const long = Math.max(size.width, size.height)
  const [there, back] = [lyingOf(draft, size), wayBackOf(draft, size)]
  return {
    toFrame: ([x, y]) => pointOf(there, { x: x * long, y: y * long }),
    toPhoto: (point) => {
      const { x, y } = pointOf(back, point)
      return [within(x / long), within(y / long)]
    },
    scaleAt: (point) => long / enlargement(back, point),
  }
}

/** Where a new gradient begins and ends in what the crop leaves, from its top, and how large a new circle is. */
const NEW_GRADIENT = [0.15, 0.6]
const NEW_CIRCLE = 0.25
const NEW_FEATHER = 50

/** A shape in the middle of what the user sees. */
export function newShape(kind: 'gradient' | 'circle', draft: Draft, size: Size): MaskShape {
  const { left, top, width, height } = cropOf(draft, size)
  const { toPhoto, scaleAt } = maskMap(draft, size)
  const middle = { x: left + width / 2, y: top + height / 2 }
  if (kind === 'gradient') {
    const [from, to] = NEW_GRADIENT.map((part) => toPhoto({ x: middle.x, y: top + part * height }))
    return { gradient: { from, to } }
  }
  const radius = limited((NEW_CIRCLE * Math.min(width, height)) / scaleAt(middle), ...CIRCLE_RADII)
  return { circle: { centre: toPhoto(middle), radii: [radius, radius], feather: NEW_FEATHER } }
}

/** The middle of a shape. */
export function middleOf({ gradient, circle }: MaskShape): number[] | undefined {
  if (gradient) return gradient.from.map((value, axis) => (value + gradient.to[axis]) / 2)
  return circle?.centre
}

/** The shape with its middle somewhere else, as far as all of it may lie there. */
export function movedTo<Shape extends MaskShape>(shape: Shape, place: readonly number[]): Shape {
  const { gradient, circle } = shape
  if (circle) return { ...shape, circle: { ...circle, centre: place.map(within) } }
  const middle = middleOf(shape)
  if (!gradient || !middle) return shape
  const ends = [gradient.from, gradient.to]
  const way = place.map((value, axis) => {
    const places = ends.map((end) => end[axis])
    return limited(value - middle[axis], -REACH - Math.min(...places), REACH - Math.max(...places))
  })
  const [from, to] = ends.map((end) => end.map((value, axis) => value + way[axis]))
  return { ...shape, gradient: { from, to } }
}

/** The shape with one end of its gradient somewhere else, but never on the other one. */
export function withEnd<Shape extends MaskShape>(shape: Shape, end: 'from' | 'to', place: readonly number[]): Shape {
  if (!shape.gradient) return shape
  const gradient = { ...shape.gradient, [end]: place.map(within) }
  const [[x, y], [toX, toY]] = [gradient.from, gradient.to]
  return Math.hypot(toX - x, toY - y) < MIN_GRADIENT ? shape : { ...shape, gradient }
}

const radians = ({ angle = 0 }: MaskCircle) => (angle * Math.PI) / 180

/** The way from the centre of a circle to a place, along its width and along its height. */
function own(circle: MaskCircle, [x, y]: readonly number[]): [number, number] {
  const [sin, cos] = [Math.sin(radians(circle)), Math.cos(radians(circle))]
  const [right, below] = [x - circle.centre[0], y - circle.centre[1]]
  return [right * cos + below * sin, below * cos - right * sin]
}

/** The place so many radii from the centre along the width and along the height. */
export function onCircle(circle: MaskCircle, along: number, beside: number): number[] {
  const [sin, cos] = [Math.sin(radians(circle)), Math.cos(radians(circle))]
  const [right, below] = [along * circle.radii[0], beside * circle.radii[1]]
  return [circle.centre[0] + right * cos - below * sin, circle.centre[1] + right * sin + below * cos]
}

/** The place on the edge of a circle on the way from its centre to a place. */
export function edgeTowards(circle: MaskCircle, place: readonly number[]): number[] {
  const [along, beside] = own(circle, place)
  const [wide, high] = [along / circle.radii[0], beside / circle.radii[1]]
  const off = Math.hypot(wide, high)
  return off === 0 ? onCircle(circle, 1, 0) : onCircle(circle, wide / off, high / off)
}

const radius = (value: number) => limited(value, ...CIRCLE_RADII)

/** The shape with the edge of its circle at a place, on the side of its width (0) or its height (1). */
export function withRadius<Shape extends MaskShape>(shape: Shape, axis: 0 | 1, place: readonly number[]): Shape {
  const { circle } = shape
  if (!circle) return shape
  return { ...shape, circle: { ...circle, radii: circle.radii.with(axis, radius(Math.abs(own(circle, place)[axis]))) } }
}

/** The shape with its circle as much larger as brings its edge to a place, in the same shape. */
export function resizedTo<Shape extends MaskShape>(shape: Shape, place: readonly number[]): Shape {
  const { circle } = shape
  if (!circle) return shape
  const [along, beside] = own(circle, place)
  const [least, most] = [Math.min(...circle.radii), Math.max(...circle.radii)]
  const wanted = Math.hypot(along / circle.radii[0], beside / circle.radii[1])
  const factor = limited(wanted, CIRCLE_RADII[0] / least, CIRCLE_RADII[1] / most)
  return { ...shape, circle: { ...circle, radii: circle.radii.map((value) => radius(value * factor)) } }
}

const HALF_TURN = 180

export function turnedBy<Shape extends MaskShape>(shape: Shape, degrees: number): Shape {
  const { circle } = shape
  if (!circle) return shape
  const angle = (circle.angle ?? 0) + degrees
  // Within half a turn either way.
  const whole = angle - 2 * HALF_TURN * Math.round(angle / (2 * HALF_TURN))
  return { ...shape, circle: { ...circle, angle: Math.round(whole * 10) / 10 } }
}

/** The shape with the top of its circle towards a place. */
export function turnedTo<Shape extends MaskShape>(shape: Shape, place: readonly number[]): Shape {
  const { circle } = shape
  if (!circle) return shape
  const [along, beside] = own(circle, place)
  return turnedBy(shape, (Math.atan2(along, -beside) / Math.PI) * HALF_TURN)
}
