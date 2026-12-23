import { describe, expect, it } from 'vitest'

import type { AssetTextLine } from '@/lib/api/schema.gen'
import { textLine } from '@/test/photo-text'

import { LAYOUT_WIDTH, placeAt, placeLines, wholeText } from './photo-text'

/** Letters all ten wide. */
const advances = (text: string) => Array.from(text, (_, index) => (index + 1) * 10)

/** In a photo twice as wide as high, a pixel of the layout is 1/4000 across and 1/2000 down. */
const at = (x: number, y: number) => ({ x: x * LAYOUT_WIDTH, y: (y * LAYOUT_WIDTH) / 2 })
const place = (lines: AssetTextLine[], x: number, y: number) => placeAt(placeLines(lines, 2), at(x, y), advances)

const upright = textLine('Milch 1,09', { left: 0.1, top: 0.1, width: 0.5, height: 0.05 })

/** The place of `line` in the photo turned by `corner`, which says where each point goes. */
const moved = (line: AssetTextLine, to: (point: { x: number; y: number }) => { x: number; y: number }) => ({
  ...line,
  corners: line.corners.map(to),
})

describe('placeLines', () => {
  it('lays a line out flat, with its words where they are', () => {
    const [line] = placeLines([upright], 2)
    expect([line?.width, line?.height, ...(line?.matrix ?? [])].map((value) => Math.round(value ?? 0))).toEqual([
      2000, 100, 1, 0, 0, 1, 400, 200,
    ])
    expect(line?.words.map(({ left, width }) => [left, width].map(Math.round))).toEqual([
      [0, 1000],
      [1200, 800],
    ])
  })

  it('turns and mirrors a line as the photo is', () => {
    const quarter = moved(upright, ({ x, y }) => ({ x: 1 - y, y: x }))
    const mirrored = moved(upright, ({ x, y }) => ({ x: 1 - x, y }))
    expect(placeLines([quarter], 1)[0]?.matrix.slice(0, 4).map(Math.round).map(Math.abs)).toEqual([0, 1, 1, 0])
    expect(placeLines([mirrored], 2)[0]?.matrix.slice(0, 4).map(Math.round)).toEqual([-1, 0, 0, 1])
  })

  it('leaves out a line without an area or without its corners', () => {
    const flat = moved(upright, ({ x }) => ({ x, y: 0.1 }))
    expect(placeLines([flat, { ...upright, corners: upright.corners.slice(0, 2) }], 2)).toEqual([])
  })
})

describe('placeAt', () => {
  const below = textLine('Brot', { left: 0.1, top: 0.3, width: 0.2, height: 0.05 })

  it('is the character boundary nearest to the point', () => {
    // “Milch” reaches from 0.1 to 0.35, so a letter is 0.05 wide.
    expect(place([upright], 0.1, 0.12)).toEqual({ line: 0, word: 0, offset: 0 })
    expect(place([upright], 0.16, 0.12)).toEqual({ line: 0, word: 0, offset: 1 })
    expect(place([upright], 0.18, 0.12)).toEqual({ line: 0, word: 0, offset: 2 })
  })

  it('goes to the nearer word in a gap, and to the ends beyond them', () => {
    expect(place([upright], 0.36, 0.12)).toEqual({ line: 0, word: 0, offset: 5 })
    expect(place([upright], 0.39, 0.12)).toEqual({ line: 0, word: 1, offset: 0 })
    expect(place([upright], 0.9, 0.12)).toEqual({ line: 0, word: 1, offset: 4 })
    expect(place([upright], 0, 0)).toEqual({ line: 0, word: 0, offset: 0 })
  })

  it('goes to the nearest line', () => {
    expect(place([upright, below], 0.12, 0.17)?.line).toBe(0)
    expect(place([upright, below], 0.12, 0.28)?.line).toBe(1)
  })

  it('follows a line that stands on its head or is mirrored', () => {
    const over = moved(upright, ({ x, y }) => ({ x: 1 - x, y: 1 - y }))
    const mirrored = moved(upright, ({ x, y }) => ({ x: 1 - x, y }))
    expect(place([over], 0.84, 0.88)).toEqual({ line: 0, word: 0, offset: 1 })
    expect(place([mirrored], 0.84, 0.12)).toEqual({ line: 0, word: 0, offset: 1 })
  })

  it('is nowhere without text', () => expect(place([], 0.5, 0.5)).toBeUndefined())
})

describe('wholeText', () => {
  it('has a line for each row, also of one whose parts stand apart', () => {
    const lines = [
      textLine('REWE Markt'),
      textLine('Milch'),
      { ...textLine('1,09 B'), goesOn: true },
      textLine('Summe 1,09'),
    ]
    expect(wholeText(lines)).toBe('REWE Markt\nMilch 1,09 B\nSumme 1,09')
    expect(wholeText([])).toBe('')
  })
})
