import { GRAIN } from '@/lib/adjustments'
import type { Grain } from '@/lib/api/schema.gen'

import { type Cells, type Pixels, type Values, wholeOf } from './grid'
import { clamp, LUMINANCE } from './space'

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

/**
 * The cells that count for each of `pixels` along a side, which are `cells` wide and begin with number `from`: the first
 * of them, counted from the `first` of all, and their parts.
 */
function side(from: number, pixels: number, cells: number) {
  const count = Math.ceil(cells) + 4
  const first = Math.floor(from * cells)
  const firsts = Int32Array.from({ length: pixels }, (_, pixel) => Math.floor((from + pixel) * cells) - first)
  const parts = Float32Array.from({ length: pixels * count }, (_, index) => {
    const pixel = Math.floor(index / count)
    // The middle of a cell is one before its number.
    const middle = first + firsts[pixel] + (index % count) - 1
    const start = from + pixel
    return (bumpBelow((start + 1) * cells - middle) - bumpBelow(start * cells - middle)) / cells
  })
  return { count, first, firsts, parts, cells: firsts[pixels - 1] + count }
}

/** The number in a cell, -1 to 1, which is always the same. */
function numberIn(column: number, row: number, seed: number): number {
  let bits = Math.imul(column, 0x9e3779b1) ^ Math.imul(row, 0x85ebca77) ^ Math.imul(seed, 0xc2b2ae3d)
  bits = Math.imul(bits ^ (bits >>> 15), 0x2c1b3c6d)
  bits = Math.imul(bits ^ (bits >>> 12), 0x297a2d39)
  bits ^= bits >>> 15
  return (bits >>> 8) / 0x800000 - 1
}

/** Where the pixels of a picture lie in its grain. */
interface Place extends Cells {
  left: number
  top: number
}

/** Adds a pattern whose pixels are `cells` wide to `moves`. */
function addPattern(moves: Values, place: Place, cells: number, seed: number, much: number): void {
  const { width, height } = place
  const [across, down] = [side(place.left, width, cells), side(place.top, height, cells)]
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
        fill(cell.line, across.first, down.first + number, seed)
      }
      add(mixed, cell.line, down.parts[row * down.count + index] * much)
    }
    spread(moves, row * width, mixed, across)
  }
}

function fill(line: Values, first: number, row: number, seed: number): void {
  for (let column = 0; column < line.length; column += 1) line[column] = numberIn(first + column, row, seed)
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

/**
 * How far grain at its full amount moves a middle grey at each pixel of a picture, or of the part of the `whole` it is,
 * in 255 steps.
 */
export function grainOf(
  { size = GRAIN.size, roughness = GRAIN.roughness }: Grain,
  { width, height }: Cells,
  whole = wholeOf({ width, height }),
): Values {
  const place = { width, height, left: whole.left, top: whole.top }
  const cells = (FINEST * COARSER ** (-size / 100)) / Math.max(whole.width, whole.height)
  const clumps = (roughness / 100) * (Math.PI / 4)
  const moves = new Float32Array(width * height)
  addPattern(moves, place, cells, 11, (DEPTH * Math.cos(clumps)) / SPREAD)
  if (clumps > 0) addPattern(moves, place, cells / CLUMPS, 12, (DEPTH * Math.sin(clumps)) / SPREAD)
  return moves
}

/** Lays grain over a picture as the server does; `moves` is what {@link grainOf} finds for it. */
export function drawGrain({ data }: Pixels, grain: Grain, moves: Values): void {
  // As the server does, whatever space the picture is in.
  const [red, green, blue] = LUMINANCE.srgb.map((part) => part / 255)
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
