import type { Perspective } from '@/lib/api/schema.gen'

export interface Point {
  x: number
  y: number
}

type Row = readonly [number, number, number]

/**
 * A map of a plane that keeps straight lines straight: the matrix that `(x, y, 1)` is multiplied by; the result is
 * divided by its last number.
 */
export type Projection = readonly [Row, Row, Row]

/** The last number is kept above this: what is that far outside the photo was beside the camera or behind it. */
const HORIZON = 1e-3

/** Goes to `(a x + c y + left, b x + d y + top)`, as the CSS function `matrix()` takes it. */
export const affine = (a: number, b: number, c: number, d: number, left: number, top: number): Projection => [
  [a, c, left],
  [b, d, top],
  [0, 0, 1],
]

const times = ([a, b, c]: Row, [first, second, third]: Projection): Row => [
  a * first[0] + b * second[0] + c * third[0],
  a * first[1] + b * second[1] + c * third[1],
  a * first[2] + b * second[2] + c * third[2],
]

/** First `map`, then `next`. */
export const followedBy = (map: Projection, next: Projection): Projection => [
  times(next[0], map),
  times(next[1], map),
  times(next[2], map),
]

const depthAt = ([, , last]: Projection, { x, y }: Point) => Math.max(last[0] * x + last[1] * y + last[2], HORIZON)

export function pointOf(map: Projection, { x, y }: Point): Point {
  const [across, down] = map
  const depth = depthAt(map, { x, y })
  return {
    x: (across[0] * x + across[1] * y + across[2]) / depth,
    y: (down[0] * x + down[1] * y + down[2]) / depth,
  }
}

/** How much larger what lies at a point gets, as a side of a square of the same area. */
export function enlargement(map: Projection, at: Point): number {
  const [[a, b, c], [d, e, f], [g, h, i]] = map
  const determinant = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
  return Math.sqrt(Math.abs(determinant) / depthAt(map, at) ** 3)
}

/** The tilt of the camera that 100 stands for, as its tangent, and how far it is from the picture in half diagonals. */
const STEEPEST = Math.tan(Math.PI / 6)
const DISTANCE = 1.2

/** What a perspective does to the pixels of a photo, and with `back` the way from there to the photo. */
export function projectionOf(
  { vertical = 0, horizontal = 0 }: Perspective,
  { width, height }: { width: number; height: number },
  back = false,
): Projection {
  const [h, v] = [(horizontal / 100) * STEEPEST, (vertical / 100) * STEEPEST]
  const slope = Math.sqrt(1 + h * h + v * v)
  const direction = back ? -1 : 1
  const fade = (direction * 2) / (DISTANCE * Math.hypot(width, height))
  const part = direction / (1 + slope)
  const own = back ? slope : 1
  const turned: Projection = [
    [own + h * h * part, h * v * part, 0],
    [h * v * part, own + v * v * part, 0],
    [h * fade, v * fade, own],
  ]
  return followedBy(
    followedBy(affine(1, 0, 0, 1, -width / 2, -height / 2), turned),
    affine(1, 0, 0, 1, width / 2, height / 2),
  )
}

/** Points as the shapes of an SVG take them. */
export const svgPoints = (points: readonly Point[]): string =>
  points.map(({ x, y }) => `${x.toFixed(2)},${y.toFixed(2)}`).join(' ')
