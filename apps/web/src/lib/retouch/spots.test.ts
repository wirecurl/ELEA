import { describe, expect, it } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'

import { areSpots, MAX_SPOTS, sameSpots, tidySpot } from './spots'

const spot: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }

describe('spots', () => {
  it('are the same without what is neutral', () => {
    expect(tidySpot({ ...spot, copies: false })).toEqual(spot)
    expect(sameSpots([spot], [{ copies: false, ...spot }])).toBe(true)
    expect(sameSpots(undefined, [])).toBe(true)
    expect(sameSpots([spot], [{ ...spot, copies: true }])).toBe(false)
    expect(sameSpots([spot], [spot, spot])).toBe(false)
  })

  it('are known when there is nothing else in them', () => {
    const [piece] = spot.pieces
    expect(areSpots([spot, { ...spot, copies: true }])).toBe(true)
    expect(areSpots([])).toBe(true)
    const others: object[] = [
      { ...spot, opacity: 50 },
      { ...spot, copies: 1 },
      { ...spot, radius: 0.5 },
      { ...spot, pieces: [] },
      { pieces: spot.pieces },
      { ...spot, pieces: [{ ...piece, turned: 90 }] },
      { ...spot, pieces: [{ ...piece, points: [] }] },
      { ...spot, pieces: [{ ...piece, points: [[0.4]] }] },
      { ...spot, pieces: [{ ...piece, from: [0.1, null] }] },
    ]
    expect(
      others.filter((other) =>
        areSpots([{ ...spot, ...other, ...('radius' in other ? {} : { radius: undefined }) } as RetouchSpot]),
      ),
    ).toEqual([])
  })

  it('are no more than there may be', () => {
    expect(areSpots(Array.from({ length: MAX_SPOTS }, () => spot))).toBe(true)
    expect(areSpots(Array.from({ length: MAX_SPOTS + 1 }, () => spot))).toBe(false)
    const long = { ...spot, pieces: Array.from({ length: 101 }, () => spot.pieces[0]) }
    expect(areSpots([long])).toBe(true)
    expect(areSpots([long, long])).toBe(false)
  })
})
