import type { TimelineBucket } from '@/lib/api/schema.gen'

/** A month is loaded in parts of up to this many assets: most in one, a large one, as after an import, in several. */
export const PART_SIZE = 2000

/** What is loaded of a month at a time. */
export interface MonthPart {
  /** Names it among the parts of a timeline. */
  key: string
  month: string
  /** Its place among the parts of the month. */
  index: number
}

/** As the end of the part's query key has it. */
const keyOf = (month: string, index: number) => `${month}/${index}`

export function partsOf({ month, count }: Pick<TimelineBucket, 'month' | 'count'>): MonthPart[] {
  const parts = Math.max(1, Math.ceil(count / PART_SIZE))
  return Array.from({ length: parts }, (_, index) => ({ key: keyOf(month, index), month, index }))
}

/** The characters of `TimelineBucket.aspects` that belong to a part. */
export const aspectsOf = ({ index }: MonthPart, aspects: string) =>
  aspects.slice(index * PART_SIZE, (index + 1) * PART_SIZE)

/** Where a part sits in the grid. */
export interface PlacedPart {
  key: string
  /** The index of its month in the grid. */
  section: number
  /** The index of its first asset in the whole grid. */
  first: number
  count: number
}

/** Places the parts of the months one after the other; `shapes` holds the aspects of each part. */
export function placeParts(months: readonly { month: string; shapes: readonly string[] }[]): PlacedPart[] {
  let first = 0
  return months.flatMap(({ month, shapes }, section) =>
    shapes.map((aspects, index) => {
      const part = { key: keyOf(month, index), section, first, count: aspects.length }
      first += part.count
      return part
    }),
  )
}

/** The parts that hold assets of `[from, to)` of the grid, as indices `[from, to)`. */
export function partsIn(parts: readonly PlacedPart[], from: number, to: number): [number, number] {
  const start = parts.findIndex((part) => part.first + part.count > from)
  if (start < 0) return [parts.length, parts.length]
  let end = start
  while ((parts[end]?.first ?? to) < to) end += 1
  return [start, end]
}
