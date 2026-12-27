import { afterEach, describe, expect, it } from 'vitest'

import type { Destination } from '@/lib/api/schema.gen'
import { baseLocale, setLocale } from '@/paraglide/runtime'
import { tripOf } from '@/test/trips'

import { tripDays, tripIdOf, tripName } from './trips'

const german = () => void setLocale('de', { reload: false })

afterEach(() => void setLocale(baseLocale, { reload: false }))

describe('the name of a trip', () => {
  const nice: Destination = { kind: 'city', name: 'Nice', de: 'Nizza' }

  it.each<[string, Destination | null, string, string]>([
    ['a city', nice, 'Nice', 'Nizza'],
    ['a city with one name', { kind: 'city', name: 'Oslo' }, 'Oslo', 'Oslo'],
    ['a region', { kind: 'region', name: 'Tuscany', de: 'Toskana' }, 'Tuscany', 'Toskana'],
    ['a country', { kind: 'countries', countryCodes: ['IT'] }, 'Italy', 'Italien'],
    ['countries', { kind: 'countries', countryCodes: ['AT', 'IT'] }, 'Austria and Italy', 'Österreich und Italien'],
    ['nothing known', null, 'Trip', 'Reise'],
  ])('is where it went: %s', (_, destination, english, inGerman) => {
    expect(tripName(tripOf({ destination }))).toBe(english)
    german()
    expect(tripName(tripOf({ destination }))).toBe(inGerman)
  })

  it('is what the user called it first of all', () => {
    expect(tripName(tripOf({ destination: nice, name: 'Honeymoon' }))).toBe('Honeymoon')
  })
})

it('lasts from the first photo of anybody to the last', () => {
  const part = (from: string, to: string) => ({ contributorId: 'a', from: `${from}:00.0`, to: `${to}:00.0` })
  const days = (...parts: ReturnType<typeof part>[]) => tripDays(tripOf({ parts })).replaceAll(/\s/g, ' ')

  expect(days(part('2024-05-15T23:59', '2024-05-17T00:01'))).toBe('May 15 – 17, 2024')
  expect(days(part('2024-05-15T10:00', '2024-06-20T10:00'), part('2024-05-16T10:00', '2024-06-02T10:00'))).toBe(
    'May 15 – June 20, 2024',
  )
  expect(days(part('2024-12-30T10:00', '2025-01-02T10:00'))).toBe('December 30, 2024 – January 2, 2025')
})

it('takes ids of the form the server gives', () => {
  expect(tripIdOf('01890a5d-ac96-7abc-8def-0123456789ab')).toBe('01890a5d-ac96-7abc-8def-0123456789ab')
  for (const text of ['', 'x', '01890a5d-ac96-7abc-8def-0123456789a', '01890a5dac967abc8def0123456789ab ']) {
    expect(tripIdOf(text)).toBeUndefined()
  }
})
