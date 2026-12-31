import { afterEach, describe, expect, it, vi } from 'vitest'

import type { JobSchedule } from '@/lib/api/schema.gen'

import { timeHere } from './server-time'

afterEach(() => {
  vi.unstubAllEnvs()
  vi.useRealTimers()
})

const schedule = (offsetSeconds: number, nextAt: string | null): JobSchedule => ({
  enabled: nextAt !== null,
  at: '03:00',
  nextAt,
  offsetSeconds,
  folder: null,
})
const winter = '2026-12-31T02:00:00Z'
const summer = '2026-07-01T01:00:00Z'

describe('timeHere', () => {
  it('is nothing where both clocks agree, also under another name of the zone', () => {
    vi.stubEnv('TZ', 'Europe/Vienna')
    expect(timeHere('03:00', schedule(3600, winter))).toBeUndefined()
    expect(timeHere('03:00', schedule(7200, summer))).toBeUndefined()
  })

  it.each([
    ['Europe/Berlin', '03:00', 0, winter, '04:00'],
    ['Europe/Berlin', '03:00', 0, summer, '05:00'],
    ['Asia/Kolkata', '20:15', 0, winter, '01:45'],
    ['America/Los_Angeles', '03:00', 3600, winter, '18:00'],
    ['Pacific/Kiritimati', '03:00', -12 * 3600, winter, '05:00'],
    ['Etc/GMT+12', '03:00', 14 * 3600, winter, '01:00'],
  ])('is the time in %s at %s of the server', (zone, at, offset, nextAt, here) => {
    vi.stubEnv('TZ', zone)
    expect(timeHere(at, schedule(offset, nextAt))).toBe(here)
  })

  it('goes by today while nothing is to run', () => {
    vi.stubEnv('TZ', 'Europe/Berlin')
    vi.useFakeTimers({ now: new Date(summer) })
    expect(timeHere('03:00', schedule(3600, null))).toBe('04:00')
    expect(timeHere('03:00', schedule(7200, null))).toBeUndefined()
  })
})
