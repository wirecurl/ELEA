import { GRAIN } from '@/lib/adjustments'
import type { Grain } from '@/lib/api/schema.gen'

import type { Pixels, Values } from './grid'
import { clamp, SRGB_LUMINANCE } from './space'

/*
 * Grain over a finished picture, by where a pixel is in what the crop leaves. The crate `elea-color` (`grain.rs`) defines
 * and explains it, and this is tested against its `grain-cases.json`.
 */

const DEPTH = 25
const FINEST = 3600
const COARSER = 4
const CLUMPS = 2.6
const SPREAD = (Math.sqrt(1 / 3) * 151) / 315

/** How much of the bump around 0 is below a place: the integral of the cubic B-spline. */
function bumpBelow(place: number): number {
  const from = 4 * clamp((place + 2) / 4)
  return [1, -4, 6, -4, 1].reduce((sum, part, knot) => sum + part * Math.max(from - knot, 0) ** 4, 0) / 24
}

/** The cells that count for each of `pixels` along a side, which are `cells` wide: the first of them, and their parts. */
function side(pixels: number, cells: number) {
  const count = Math.ceil(cells) + 4
  const firsts = Int32Array.from({ length: pixels }, (_, pixel) => Math.floor(pixel * cells))
  const parts = Float32Array.from({ length: pixels * count }, (_, index) => {
    const pixel = Math.floor(index / count)
    // The middle of a cell is one before its number.
    const middle = firsts[pixel] + (index % count) - 1
    return (bumpBelow((pixel + 1) * cells - middle) - bumpBelow(pixel * cells - middle)) / cells
  })
  return { count, firsts, parts, cells: firsts[pixels - 1] + count }
}

/** The number in a cell, -1 to 1, which is always the same. */
function numberIn(column: number, row: number, seed: number): number {
  let bits = Math.imul(column, 0x9e3779b1) ^ Math.imul(row, 0x85ebca77) ^ Math.imul(seed, 0xc2b2ae3d)
  bits = Math.imul(bits ^ (bits >>> 15), 0x2c1b3c6d)
  bits = Math.imul(bits ^ (bits >>> 12), 0x297a2d39)
  bits ^= bits >>> 15
  return (bits >>> 8) / 0x800000 - 1
}

/** Adds a pattern whose pixels are `cells` wide to `moves`. */
function addPattern(moves: Values, width: number, height: number, cells: number, seed: number, much: number): void {
  const [across, down] = [side(width, cells), side(height, cells)]
  // The rows of cells that count for a row of pixels, each where its number leaves it when divided by how many there are.
  const held = Array.from({ length: down.count }, () => ({ number: -1, line: new Float32Array(across.cells) }))
  const mixed = new Float32Array(across.cells)
  for (let row = 0; row < height; row += 1) {
    mixed.fill(0)
    for (let index = 0; index < down.count; index += 1) {
      const number = down.firsts[row] + index
      const cell = held[number % down.count]
      if (cell.number !== number) {
        cell.number = number
        fill(cell.line, number, seed)
      }
      add(mixed, cell.line, down.parts[row * down.count + index] * much)
    }
    spread(moves, row * width, mixed, across)
  }
}

function fill(line: Values, row: number, seed: number): void {
  for (let column = 0; column < line.length; column += 1) line[column] = numberIn(column, row, seed)
}

function add(mixed: Values, line: Values, part: number): void {
  for (let column = 0; column < mixed.length; column += 1) mixed[column] += line[column] * part
}

/** Adds a row of cells to the pixels from `start` on. */
function spread(moves: Values, start: number, mixed: Values, { count, firsts, parts }: ReturnType<typeof side>): void {
  let at = 0
  for (let column = 0; column < firsts.length; column += 1) {
    let sum = 0
    for (const end = at + count, cell = firsts[column] - at; at < end; at += 1) sum += mixed[cell + at] * parts[at]
    moves[start + column] += sum
  }
}

/** How far grain at its full amount moves a middle grey at each pixel of a picture, in 255 steps. */
export function grainOf(
  { size = GRAIN.size, roughness = GRAIN.roughness }: Grain,
  width: number,
  height: number,
): Values {
  const cells = (FINEST * COARSER ** (-size / 100)) / Math.max(width, height)
  const clumps = (roughness / 100) * (Math.PI / 4)
  const moves = new Float32Array(width * height)
  addPattern(moves, width, height, cells, 11, (DEPTH * Math.cos(clumps)) / SPREAD)
  if (clumps > 0) addPattern(moves, width, height, cells / CLUMPS, 12, (DEPTH * Math.sin(clumps)) / SPREAD)
  return moves
}

/** Lays grain over a picture as the server does; `moves` is what {@link grainOf} finds for it. */
export function drawGrain({ data, width, height }: Pixels, grain: Grain, moves = grainOf(grain, width, height)): void {
  const [red, green, blue] = SRGB_LUMINANCE.map((part) => part / 255)
  const amount = (4 * (grain.amount ?? 0)) / 100
  for (let index = 0, at = 0; index < moves.length; index += 1, at += 4) {
    const [r, g, b] = [data[at], data[at + 1], data[at + 2]]
    const light = r * red + g * green + b * blue
    const step = amount * light * (1 - light) * moves[index]
    data[at] = moved(r, step)
    data[at + 1] = moved(g, step)
    data[at + 2] = moved(b, step)
  }
}

/** A channel that is near its end moves less both ways. */
function moved(channel: number, step: number): number {
  const room = channel < 128 ? channel : 255 - channel
  return channel + (step < -room ? -room : step > room ? room : step)
}
