import type { Adjustments, CurvePoint } from '@/lib/api/schema.gen'

import { clamp, decode, encode } from './space'

/** Where the light starts to be rolled off when some of it would rise above white. */
const SHOULDER = 0.5

/** How much a slider at its end does. */
const CONTRAST = 1.6
const RECOVER = 1.13
const DEEPEN = 0.9
const WHITES = 0.15
const BLACKS = 0.12

/** The end of a tone curve's axes. */
export const CURVE_END = 255

export type Bend = (value: number) => number

/** A natural cubic spline through the points, level before the first and after the last, from and to 0 to 1. */
export function spline(given: readonly CurvePoint[] | undefined): Bend | undefined {
  if (!given || given.length < 2) return undefined
  const points = given.map(({ x, y }) => ({ x: x / CURVE_END, y: y / CURVE_END }))
  // The second derivative at each point, by the tridiagonal system of a natural spline, solved forwards and back.
  const bend = points.map(() => 0)
  const carry = points.map(() => 0)
  for (let index = 1; index < points.length - 1; index += 1) {
    const [before, here, after] = [points[index - 1], points[index], points[index + 1]]
    const share = (here.x - before.x) / (after.x - before.x)
    const pivot = share * bend[index - 1] + 2
    bend[index] = (share - 1) / pivot
    const turn = (after.y - here.y) / (after.x - here.x) - (here.y - before.y) / (here.x - before.x)
    carry[index] = ((6 * turn) / (after.x - before.x) - share * carry[index - 1]) / pivot
  }
  for (let index = points.length - 2; index > 0; index -= 1) {
    bend[index] = bend[index] * bend[index + 1] + carry[index]
  }
  bend[0] = 0
  const last = points[points.length - 1]
  return (x) => {
    if (x < points[0].x) return points[0].y
    if (x >= last.x) return last.y
    let next = 1
    while (points[next].x <= x) next += 1
    const [low, high] = [points[next - 1], points[next]]
    const width = high.x - low.x
    const [a, b] = [(high.x - x) / width, (x - low.x) / width]
    const bent = (a * a * a - a) * bend[next - 1] + (b * b * b - b) * bend[next]
    return clamp(a * low.y + b * high.y + (bent * width * width) / 6)
  }
}

/**
 * What light, 0 to the brightest there can be, becomes, or `undefined` when nothing changes. `white` is the brightest
 * light a white pixel of the photo has after exposure and white balance.
 */
export function light(adjustments: Adjustments, white: number): Bend | undefined {
  const part = (amount = 0) => amount / 100
  const { contrast, highlights, shadows, whites, blacks } = adjustments
  const curve = spline(adjustments.curves?.master)
  const changes = curve !== undefined || white > 1 || [contrast, highlights, shadows, whites, blacks].some(Boolean)
  if (!changes) return undefined
  const lift = part(shadows) * (part(shadows) > 0 ? RECOVER : DEEPEN)
  const pull = part(highlights) * (part(highlights) < 0 ? RECOVER : DEEPEN)
  const [steeper, top, bottom] = [part(contrast) * CONTRAST, part(whites) * WHITES, part(blacks) * BLACKS]
  return (value) => {
    let x = encode(rolledOff(value, white))
    x = clamp(x + top * x * x + bottom * (1 - x) ** 3)
    x = x + lift * x * (1 - x) ** 3 + pull * x ** 3 * (1 - x)
    x += steeper * x * (1 - x) * (x - 0.5)
    return decode(curve ? curve(x) : x)
  }
}

/** Unchanged up to the shoulder, then ever flatter up to 1 for the brightest light. */
function rolledOff(value: number, white: number): number {
  if (white <= 1 || value <= SHOULDER) return Math.min(value, 1)
  const room = 1 - SHOULDER
  const [above, most] = [(value - SHOULDER) / room, (white - SHOULDER) / room]
  return Math.min(SHOULDER + (room * above) / (1 + above * (1 - 1 / most)), 1)
}
