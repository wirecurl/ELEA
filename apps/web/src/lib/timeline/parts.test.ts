import { describe, expect, it } from 'vitest'

import { aspectsOf, PART_SIZE, partsIn, partsOf, placeParts } from './parts'

describe('partsOf', () => {
  it('loads a month in one part, and a large one in several that hold all of it once', () => {
    for (const count of [0, 1, PART_SIZE]) {
      expect(partsOf({ month: '2024-06', count })).toEqual([{ key: '2024-06/0', month: '2024-06', index: 0 }])
    }
    const parts = partsOf({ month: '2024-06', count: 2 * PART_SIZE + 1 })
    expect(parts.map(({ key, index }) => [key, index])).toEqual([
      ['2024-06/0', 0],
      ['2024-06/1', 1],
      ['2024-06/2', 2],
    ])
    const aspects = `${'a'.repeat(PART_SIZE)}${'b'.repeat(PART_SIZE)}c`
    expect(parts.map((part) => aspectsOf(part, aspects))).toEqual(['a'.repeat(PART_SIZE), 'b'.repeat(PART_SIZE), 'c'])
    expect(partsOf({ month: '2024-06', count: 2 * PART_SIZE })).toHaveLength(2)
  })
})

describe('placeParts', () => {
  const parts = placeParts([
    { month: '2024-06', shapes: ['ggg', 'gg'] },
    { month: '2024-05', shapes: [''] },
    { month: '2024-04', shapes: ['g'] },
  ])

  it('places the parts one after the other', () => {
    expect(parts).toEqual([
      { key: '2024-06/0', section: 0, first: 0, count: 3 },
      { key: '2024-06/1', section: 0, first: 3, count: 2 },
      { key: '2024-05/0', section: 1, first: 5, count: 0 },
      { key: '2024-04/0', section: 2, first: 5, count: 1 },
    ])
  })

  it('finds the parts in a range of the grid', () => {
    expect(partsIn(parts, 0, 1)).toEqual([0, 1])
    expect(partsIn(parts, 2, 4)).toEqual([0, 2])
    expect(partsIn(parts, 3, 5)).toEqual([1, 2])
    expect(partsIn(parts, 5, 6)).toEqual([3, 4])
    expect(partsIn(parts, 3, 3)).toEqual([1, 1])
    expect(partsIn(parts, 6, 9)).toEqual([4, 4])
    expect(partsIn([], 0, 0)).toEqual([0, 0])
  })
})
