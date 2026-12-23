import type { TimelineScope } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** A memory as its address carries it: what was taken on the day of `date` in an earlier year. */
export interface MemoryOf {
  /** The day it is remembered on, `YYYY-MM-DD`. */
  date: string
  year: number
  scope: TimelineScope
}

const yearOf = (date: string) => Number(date.slice(0, 4))

function isDay(text: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) return false
  const time = new Date(`${text}T00:00:00Z`)
  return !Number.isNaN(time.getTime()) && time.toISOString().startsWith(text)
}

/** The memory an address names, unless its day does not exist or its year is not an earlier one. */
export function memoryOf(date: string, year: string, scope: TimelineScope): MemoryOf | undefined {
  if (!isDay(date) || !/^(0|[1-9]\d{0,3})$/.test(year) || Number(year) >= yearOf(date)) return undefined
  return { date, year: Number(year), scope }
}

/** How long ago a memory was on the day it is remembered, such as "3 years ago". */
export function yearsAgo(date: string, year: number): string {
  const count = yearOf(date) - year
  return m.memory_years_ago({ count, shown: formatCount(count) })
}
