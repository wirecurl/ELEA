import { describe, expect, it } from 'vitest'

import type { TimelineBucket } from '@/lib/api/schema.gen'

import { layout, metricsFor, type MonthState } from './layout'
import { yearMarks } from './scrubber'

/** Every month from December of `newest` back to January of `oldest`, newest first, sharing `assets` evenly. */
function generated(newest: number, oldest: number, assets: number): TimelineBucket[] {
  const months: string[] = []
  for (let year = newest; year >= oldest; year -= 1) {
    for (let month = 12; month >= 1; month -= 1) months.push(`${year}-${String(month).padStart(2, '0')}`)
  }
  return months.map((month, index) => ({
    month,
    count: Math.floor(assets / months.length) + (index < assets % months.length ? 1 : 0),
  }))
}

describe('year marks', () => {
  it('labels each year at its newest month, from the top', () => {
    const buckets = [
      { month: '2024-06', count: 3 },
      { month: '2024-01', count: 1 },
      { month: '2023-12', count: 2 },
      { month: '2021-05', count: 1 },
      { month: '2021-02', count: 1 },
    ]
    expect(yearMarks(buckets, 400, 10)).toEqual([
      { year: '2024', bucket: 0, offset: 0 },
      { year: '2023', bucket: 2, offset: 200 },
      { year: '2021', bucket: 3, offset: 300 },
    ])
  })

  it('leaves out years that would crowd the one above', () => {
    const buckets = generated(2024, 1975, 1000)
    const marks = yearMarks(buckets, 600, 20)
    expect(marks[0]).toEqual({ year: '2024', bucket: 0, offset: 0 })
    expect(marks.length).toBeLessThanOrEqual(31)
    expect(marks.length).toBeGreaterThan(20)
    for (const [index, mark] of marks.entries()) {
      if (index > 0) expect(mark.offset - (marks[index - 1]?.offset ?? 0)).toBeGreaterThanOrEqual(20)
    }
  })

  it('places a single month at the top and nothing without months', () => {
    expect(yearMarks([{ month: '2024-06', count: 1 }], 300, 10)).toEqual([{ year: '2024', bucket: 0, offset: 0 }])
    expect(yearMarks([], 300, 10)).toEqual([])
  })
})

describe('a timeline of 100,000 assets', () => {
  const buckets = generated(2026, 1977, 100_000)
  const pending = (): MonthState => ({ status: 'pending' })

  it('lays out its months and marks its years in a few milliseconds', () => {
    const metrics = metricsFor(1200)
    const started = performance.now()
    const timeline = layout(buckets, pending, metrics)
    const marks = yearMarks(buckets, 900, 18)
    const elapsed = performance.now() - started

    expect(buckets).toHaveLength(600)
    expect(buckets.reduce((sum, bucket) => sum + bucket.count, 0)).toBe(100_000)
    expect(timeline.items).toHaveLength(1200)
    expect(marks.length).toBeGreaterThan(30)
    // Generous for a loaded machine; the work is linear in the months, not the assets.
    expect(elapsed).toBeLessThan(250)
  })
})
