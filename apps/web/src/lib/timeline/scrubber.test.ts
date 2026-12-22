import { describe, expect, it } from 'vitest'

import type { TimelineBucket } from '@/lib/api/schema.gen'
import { bucket } from '@/test/timeline'

import { defaultLevel, gridLayout, gridMetrics } from './grid'
import { yearMarks } from './scrubber'

/** Every month from December of `newest` back to January of `oldest`, newest first, sharing `assets` evenly. */
function generated(newest: number, oldest: number, assets: number): TimelineBucket[] {
  const months: string[] = []
  for (let year = newest; year >= oldest; year -= 1) {
    for (let month = 12; month >= 1; month -= 1) months.push(`${year}-${String(month).padStart(2, '0')}`)
  }
  return months.map((month, index) =>
    bucket(month, Math.floor(assets / months.length) + (index < assets % months.length ? 1 : 0)),
  )
}

/** Each month an equal share of the way. */
const evenly = (buckets: readonly TimelineBucket[]) => (bucket: number) =>
  buckets.length > 1 ? bucket / (buckets.length - 1) : 0

describe('year marks', () => {
  it('labels each year at its newest month, from the top', () => {
    const buckets = [
      bucket('2024-06', 3),
      bucket('2024-01', 1),
      bucket('2023-12', 2),
      bucket('2021-05', 1),
      bucket('2021-02', 1),
    ]
    expect(yearMarks(buckets, evenly(buckets), 400, 10)).toEqual([
      { year: '2024', bucket: 0, offset: 0 },
      { year: '2023', bucket: 2, offset: 200 },
      { year: '2021', bucket: 3, offset: 300 },
    ])
  })

  it('labels each year as far down as its months lie on the page, and within the scrubber', () => {
    const buckets = [bucket('2024-06', 300), bucket('2023-12', 10), bucket('2022-02', 10)]
    const fractions = [-0.01, 0.9, 1.2]
    expect(yearMarks(buckets, (index) => fractions[index] ?? 0, 400, 10)).toEqual([
      { year: '2024', bucket: 0, offset: 0 },
      { year: '2023', bucket: 1, offset: 360 },
      { year: '2022', bucket: 2, offset: 400 },
    ])
  })

  it('leaves out years that would crowd the one above', () => {
    const buckets = generated(2024, 1975, 1000)
    const marks = yearMarks(buckets, evenly(buckets), 600, 20)
    expect(marks[0]).toEqual({ year: '2024', bucket: 0, offset: 0 })
    expect(marks.length).toBeLessThanOrEqual(31)
    expect(marks.length).toBeGreaterThan(20)
    for (const [index, mark] of marks.entries()) {
      if (index > 0) expect(mark.offset - (marks[index - 1]?.offset ?? 0)).toBeGreaterThanOrEqual(20)
    }
  })

  it('places a single month at the top and nothing without months', () => {
    const single = [bucket('2024-06', 1)]
    expect(yearMarks(single, evenly(single), 300, 10)).toEqual([{ year: '2024', bucket: 0, offset: 0 }])
    expect(yearMarks([], evenly([]), 300, 10)).toEqual([])
  })
})

describe('a timeline of 100,000 assets', () => {
  const buckets = generated(2026, 1977, 100_000)

  it('lays out its months and marks its years in a few milliseconds', () => {
    const started = performance.now()
    const grid = gridLayout(buckets, gridMetrics(1200, defaultLevel(1200)))
    const marks = yearMarks(buckets, evenly(buckets), 900, 18)
    const elapsed = performance.now() - started

    expect(buckets).toHaveLength(600)
    expect(buckets.reduce((sum, bucket) => sum + bucket.count, 0)).toBe(100_000)
    expect(grid.months).toHaveLength(600)
    expect(grid.x).toHaveLength(100_000)
    expect(marks.length).toBeGreaterThan(30)
    // Generous for a loaded machine.
    expect(elapsed).toBeLessThan(250)
  })
})
