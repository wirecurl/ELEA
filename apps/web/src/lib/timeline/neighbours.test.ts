import { describe, expect, it } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { bucket } from '@/test/timeline'

import { monthOf, neighbours } from './neighbours'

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

const buckets = [bucket('2024-06', 2), bucket('2024-05', 1), bucket('2024-04', 2)]
const loaded: Record<string, TimelineAsset[]> = {
  '2024-06': [asset('a'), asset('b')],
  '2024-05': [asset('c')],
  '2024-04': [asset('d'), asset('e')],
}

describe('neighbours', () => {
  it('finds the assets beside one within its month', () => {
    expect(neighbours(buckets, (month) => loaded[month], '2024-04', 'd')).toMatchObject({
      current: { id: 'd' },
      previous: { id: 'c' },
      next: { id: 'e' },
      newerMonth: '2024-05',
      olderMonth: undefined,
    })
  })

  it('crosses into the months before and after', () => {
    const result = neighbours(buckets, (month) => loaded[month], '2024-05', 'c')
    expect([result.previous?.id, result.next?.id]).toEqual(['b', 'd'])
  })

  it('stops at the ends of the timeline and where a month is still loading', () => {
    expect(neighbours(buckets, (month) => loaded[month], '2024-06', 'a').previous).toBeUndefined()
    expect(neighbours(buckets, (month) => loaded[month], '2024-04', 'e').next).toBeUndefined()
    const loading = neighbours(buckets, (month) => (month === '2024-05' ? loaded[month] : undefined), '2024-05', 'c')
    expect(loading).toMatchObject({ current: { id: 'c' }, newerMonth: '2024-06', olderMonth: '2024-04' })
    expect([loading.previous, loading.next]).toEqual([undefined, undefined])
  })

  it('knows nothing of an asset the timeline does not show', () => {
    expect(neighbours(buckets, (month) => loaded[month], '2024-05', 'archived')).toEqual({})
    expect(neighbours(buckets, () => undefined, '2024-05', 'c')).toEqual({})
    expect(neighbours(buckets, (month) => loaded[month], '2023-01', 'c')).toEqual({})
  })
})

describe('monthOf', () => {
  it('takes the local capture date, else the arrival, or always the arrival', () => {
    const capture = { local: '2024-05-31T23:30:00.000000000', offsetSeconds: 7200, source: 'offset' as const }
    expect(monthOf({ capture, createdAt: '2024-07-01T00:00:00Z' })).toBe('2024-05')
    expect(monthOf({ capture: null, createdAt: '2024-07-01T00:00:00Z' })).toBe('2024-07')
    expect(monthOf({ capture, createdAt: '2024-07-01T00:00:00Z' }, 'added')).toBe('2024-07')
  })
})
