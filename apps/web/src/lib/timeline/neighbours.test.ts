import { describe, expect, it } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { bucket } from '@/test/timeline'

import { monthOf, neighbours } from './neighbours'
import { type MonthPart, PART_SIZE, partsOf } from './parts'

const asset = (id: string): TimelineAsset => ({
  id,
  libraryId: 'library',
  contributorId: 'user',
  kind: 'image',
  aspectRatio: 1,
  favourite: false,
  livePhoto: false,
  raw: false,
})

const parts = [bucket('2024-06', 2), bucket('2024-05', PART_SIZE + 1), bucket('2024-04', 2)].flatMap(partsOf)
const [june, may, restOfMay, april] = parts
const loaded: Record<string, TimelineAsset[]> = {
  '2024-06/0': [asset('a'), asset('b')],
  '2024-05/0': [asset('c'), asset('d')],
  '2024-05/1': [asset('e')],
  '2024-04/0': [asset('f'), asset('g')],
}
const assetsOf = ({ key }: MonthPart) => loaded[key]

describe('neighbours', () => {
  if (!june || !may || !restOfMay || !april) throw new Error('four parts')

  it('finds the assets beside one within its part', () => {
    expect(neighbours(parts, assetsOf, april, 'g')).toEqual({
      current: asset('g'),
      previous: asset('f'),
      next: undefined,
      newer: restOfMay,
      older: undefined,
    })
  })

  it('crosses into the parts and months before and after', () => {
    const beside = (part: MonthPart, id: string) => {
      const { previous, next } = neighbours(parts, assetsOf, part, id)
      return [previous?.id, next?.id]
    }
    expect(beside(may, 'c')).toEqual(['b', 'd'])
    expect(beside(may, 'd')).toEqual(['c', 'e'])
    expect(beside(restOfMay, 'e')).toEqual(['d', 'f'])
  })

  it('stops at the ends of the timeline and where a part is still loading', () => {
    expect(neighbours(parts, assetsOf, june, 'a').previous).toBeUndefined()
    expect(neighbours(parts, assetsOf, april, 'g').next).toBeUndefined()
    const loading = neighbours(parts, (part) => (part === restOfMay ? assetsOf(part) : undefined), restOfMay, 'e')
    expect(loading).toEqual({ current: asset('e'), newer: may, older: april, previous: undefined, next: undefined })
  })

  it('knows nothing of an asset the timeline does not show', () => {
    expect(neighbours(parts, assetsOf, may, 'archived')).toEqual({})
    expect(neighbours(parts, () => undefined, may, 'c')).toEqual({})
  })
})

describe('monthOf', () => {
  it('takes the local capture date, else the arrival, or always the arrival', () => {
    const capture = { local: '2024-05-31T23:30:00.000000000', offsetSeconds: 7200, source: 'offset' as const }
    const createdAt = '2024-07-01T00:00:00Z'
    const library = { view: 'library', scope: 'all' } as const
    expect(monthOf({ capture, createdAt }, library)).toBe('2024-05')
    expect(monthOf({ capture: null, createdAt }, library)).toBe('2024-07')
    expect(monthOf({ capture, createdAt }, { ...library, collection: 'selfies' })).toBe('2024-05')
    expect(monthOf({ capture, createdAt }, { ...library, order: 'added' })).toBe('2024-07')
    expect(monthOf({ capture, createdAt }, { ...library, collection: 'recentlyAdded' })).toBe('2024-07')
    expect(monthOf({ capture, createdAt }, { ...library, collection: 'recentlyEdited' })).toBeUndefined()
  })
})
