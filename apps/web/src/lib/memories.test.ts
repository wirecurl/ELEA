import { afterEach, describe, expect, it } from 'vitest'

import { getLocale, overwriteGetLocale } from '@/paraglide/runtime'

import { memoryOf, yearsAgo } from './memories'

const originalGetLocale = getLocale

afterEach(() => overwriteGetLocale(originalGetLocale))

describe('memories', () => {
  it('takes the day and the year from an address', () => {
    expect(memoryOf('2026-12-23', '2023', 'shared')).toEqual({ date: '2026-12-23', year: 2023, scope: 'shared' })
    expect(memoryOf('2028-02-29', '2024', 'all')).toEqual({ date: '2028-02-29', year: 2024, scope: 'all' })
  })

  it('refuses days that do not exist and years that are not earlier', () => {
    const refused = [
      ['2026-02-29', '2024'],
      ['2026-13-01', '2024'],
      ['2026-1-1', '2024'],
      ['today', '2024'],
      ['2026-12-23', '2026'],
      ['2026-12-23', '2027'],
      ['2026-12-23', '-1'],
      ['2026-12-23', '02023'],
      ['2026-12-23', '2023.5'],
      ['2026-12-23', ''],
    ] as const
    expect(refused.filter(([date, year]) => memoryOf(date, year, 'all') !== undefined)).toEqual([])
  })

  it('says how long ago it was in both languages', () => {
    overwriteGetLocale(() => 'en')
    expect([yearsAgo('2026-01-01', 2025), yearsAgo('2026-01-01', 2023)]).toEqual(['1 year ago', '3 years ago'])
    overwriteGetLocale(() => 'de')
    expect([yearsAgo('2026-12-31', 2025), yearsAgo('2026-12-31', 2023)]).toEqual(['Vor 1 Jahr', 'Vor 3 Jahren'])
  })
})
