import type { TimelineBucket } from '@/lib/api/schema.gen'

/** A year's label along the scrubber, beside the newest of its months. */
export interface YearMark {
  year: string
  /** The index of that month in the buckets. */
  bucket: number
  /** Pixels from the top of the scrubber. */
  offset: number
}

/**
 * The years to label along a scrubber `height` pixels tall over `buckets` (newest first), each where its newest month
 * is, as a fraction of the way from the top. A year whose label would come closer than `gap` to the one above it is
 * left out.
 */
export function yearMarks(
  buckets: readonly TimelineBucket[],
  fractionOf: (bucket: number) => number,
  height: number,
  gap: number,
): YearMark[] {
  const marks: YearMark[] = []
  let year: string | undefined
  let previous = Number.NEGATIVE_INFINITY
  buckets.forEach(({ month }, bucket) => {
    if (year !== undefined && month.startsWith(year)) return
    year = month.slice(0, 4)
    const offset = Math.min(Math.max(fractionOf(bucket), 0), 1) * height
    if (offset - previous < gap) return
    marks.push({ year, bucket, offset })
    previous = offset
  })
  return marks
}
