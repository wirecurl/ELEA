import type { JobSchedule } from '@/lib/api/schema.gen'

const DAY = 24 * 60

/** What the browser's clock shows at `at`, an `HH:MM` of the server; nothing where the two clocks agree. */
export function timeHere(at: string, { nextAt, offsetSeconds }: JobSchedule): string | undefined {
  const here = -(nextAt == null ? new Date() : new Date(nextAt)).getTimezoneOffset()
  const ahead = here - Math.round(offsetSeconds / 60)
  if (ahead === 0) return undefined
  const [hour = 0, minute = 0] = at.split(':').map(Number)
  const time = (hour * 60 + minute + ahead + 2 * DAY) % DAY
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${pad(Math.floor(time / 60))}:${pad(time % 60)}`
}
