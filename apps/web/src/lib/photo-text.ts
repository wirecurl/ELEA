import type { AssetTextLine, AssetTextWord } from '@/lib/api/schema.gen'

import type { Size } from './face-tags'
import { linksIn, type TextLink } from './text-links'

/**
 * The width the text is laid out in, whatever the size the photo shows at: large, so that small print stays above the
 * smallest font size a browser allows.
 */
export const LAYOUT_WIDTH = 4000

interface Point {
  x: number
  y: number
}

/** A word in its line, in pixels of the layout along the line. */
export interface PlacedWord extends Pick<AssetTextWord, 'text' | 'found'> {
  left: number
  width: number
}

/** A line as it is laid out: flat, and put over the photo by `matrix`. */
export interface PlacedLine extends Size {
  /** `a, b, c, d, e, f` as in the CSS function; it also turns the line, and mirrors it in a mirrored photo. */
  matrix: readonly [number, number, number, number, number, number]
  corners: readonly Point[]
  words: PlacedWord[]
  links: TextLink[]
  /** Whether it goes on in the row of the line before. */
  goesOn: boolean
}

/** A place in the text: before the character `offset` of a word. */
export interface TextPlace {
  line: number
  word: number
  offset: number
}

/** How far each of the characters of a text reaches, in any unit. */
export type Advances = (text: string) => readonly number[]

/** Lays the lines out over a photo of `aspect`; one without an area, as a broken answer has it, is left out. */
export function placeLines(lines: readonly AssetTextLine[], aspect: number): PlacedLine[] {
  const height = LAYOUT_WIDTH / aspect
  return lines.flatMap((line) => {
    const corners = line.corners.map(({ x, y }) => ({ x: x * LAYOUT_WIDTH, y: y * height }))
    const [start, end, , below] = corners
    if (!start || !end || !below) return []
    const along = { x: end.x - start.x, y: end.y - start.y }
    const down = { x: below.x - start.x, y: below.y - start.y }
    const size = { width: Math.hypot(along.x, along.y), height: Math.hypot(down.x, down.y) }
    if (!(size.width > 0 && size.height > 0)) return []
    return [
      {
        ...size,
        matrix: [
          along.x / size.width,
          along.y / size.width,
          down.x / size.height,
          down.y / size.height,
          start.x,
          start.y,
        ] as const,
        corners,
        words: line.words.map(({ text, found, start: from, end: to }) => ({
          text,
          found,
          left: from * size.width,
          width: Math.max(to - from, 0) * size.width,
        })),
        links: linksIn(line.words.map((word) => word.text)),
        goesOn: line.goesOn,
      },
    ]
  })
}

/** `point` of the layout as the line sees it: along it and down from its upper edge. */
function onLine({ matrix: [a, b, c, d, e, f] }: PlacedLine, point: Point): Point {
  const [x, y] = [point.x - e, point.y - f]
  const determinant = a * d - b * c
  if (determinant === 0) return { x: 0, y: 0 }
  return { x: (d * x - c * y) / determinant, y: (a * y - b * x) / determinant }
}

const outside = (value: number, length: number) => Math.max(-value, value - length, 0)

/** The character of the text nearest to `point`, so a selection goes on where the pointer leaves the text. */
export function placeAt(lines: readonly PlacedLine[], point: Point, advances: Advances): TextPlace | undefined {
  let nearest: { index: number; line: PlacedLine; x: number; distance: number } | undefined
  for (const [index, line] of lines.entries()) {
    const { x, y } = onLine(line, point)
    const distance = Math.hypot(outside(x, line.width), outside(y, line.height))
    if (line.words.length > 0 && (!nearest || distance < nearest.distance)) nearest = { index, line, x, distance }
  }
  if (!nearest) return undefined
  const { index, line, x } = nearest
  // A crop may have cut away the words between two; from the middle of the gap on, the next one is nearer.
  const next = line.words.findIndex(({ left, width }, at) => x < (left + width + (line.words[at + 1]?.left ?? x)) / 2)
  const word = next === -1 ? line.words.length - 1 : next
  const placed = line.words[word]
  if (!placed) return undefined
  const reaches = advances(placed.text)
  const total = reaches.at(-1) ?? 0
  const at = placed.width > 0 ? ((x - placed.left) / placed.width) * total : 0
  const offset = reaches.filter((reach, character) => (reach + (reaches[character - 1] ?? 0)) / 2 <= at).length
  return { line: index, word, offset: Math.min(offset, placed.text.length) }
}

/** What stands between a word and the one before it. */
export function separatorBefore(lines: readonly Pick<PlacedLine, 'goesOn'>[], line: number, word: number): string {
  if (word > 0) return ' '
  return line === 0 ? '' : lines[line]?.goesOn ? ' ' : '\n'
}

/** All of the text, a row of the photo per line. */
export const wholeText = (lines: readonly AssetTextLine[]): string =>
  lines
    .flatMap((line, at) => line.words.map(({ text }, word) => separatorBefore(lines, at, word) + text))
    .join('')
    .trimStart()
