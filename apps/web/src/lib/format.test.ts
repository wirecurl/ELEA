import { afterEach, describe, expect, it } from 'vitest'

import { getLocale, overwriteGetLocale } from '@/paraglide/runtime'

import {
  formatBytes,
  formatCoordinates,
  formatCountry,
  formatDate,
  formatDateTime,
  formatExactTime,
  formatDay,
  formatDayRange,
  formatDuration,
  formatList,
  formatMonth,
  formatOffset,
  formatPlace,
  formatPlaceArea,
  formatSeconds,
  formatTenths,
  formatWallClock,
} from './format'

const originalGetLocale = getLocale

afterEach(() => {
  overwriteGetLocale(originalGetLocale)
})

describe('format', () => {
  const iso = '2026-12-22T14:05:00Z'
  const expected = (locale: string, options: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat(locale, options).format(new Date(iso))

  it('writes dates in the interface language', () => {
    overwriteGetLocale(() => 'de')
    expect(formatDate(iso)).toBe(expected('de', { dateStyle: 'medium' }))
    overwriteGetLocale(() => 'en')
    expect(formatDate(iso)).toBe(expected('en', { dateStyle: 'medium' }))
  })

  it('adds the time when asked', () => {
    overwriteGetLocale(() => 'en')
    expect(formatDateTime(iso)).toBe(expected('en', { dateStyle: 'medium', timeStyle: 'short' }))
    expect(formatDateTime(iso)).not.toBe(formatDate(iso))
    expect(formatExactTime(iso)).toBe(expected('en', { dateStyle: 'medium', timeStyle: 'medium' }))
  })

  it('joins names in the interface language', () => {
    overwriteGetLocale(() => 'de')
    expect(formatList(['Ben'])).toBe('Ben')
    expect(formatList(['Ben', 'Cleo', 'Dora'])).toBe('Ben, Cleo und Dora')
    overwriteGetLocale(() => 'en')
    expect(formatList(['Ben', 'Cleo'])).toBe('Ben and Cleo')
  })
})

describe('days', () => {
  it('names a day as written, whatever the browser zone', () => {
    overwriteGetLocale(() => 'en')
    expect(formatDay('2024-05-01')).toBe('May 1, 2024')
    expect(formatDay('1970-01-01')).toBe('January 1, 1970')
    overwriteGetLocale(() => 'de')
    expect(formatDay('2024-12-31')).toBe('31. Dezember 2024')
  })
})

describe('media formats', () => {
  it('names a month in the interface language', () => {
    overwriteGetLocale(() => 'en')
    expect(formatMonth('2024-05')).toBe('May 2024')
    expect(formatMonth('1969-12')).toBe('December 1969')
    overwriteGetLocale(() => 'de')
    expect(formatMonth('2024-03')).toBe('März 2024')
  })

  it('shows a capture time as the clock read, whatever the browser zone', () => {
    overwriteGetLocale(() => 'en')
    expect(formatWallClock('2024-05-31T23:30:15.500000000')).toBe(
      new Intl.DateTimeFormat('en', { dateStyle: 'long', timeStyle: 'short', timeZone: 'UTC' }).format(
        Date.UTC(2024, 4, 31, 23, 30),
      ),
    )
    expect(formatWallClock('2024-05-31T23:30:15.500000000')).toContain('31')
  })

  it('writes offsets with sign, hours and minutes', () => {
    expect(formatOffset(7200)).toBe('UTC+02:00')
    expect(formatOffset(0)).toBe('UTC+00:00')
    expect(formatOffset(-19_800)).toBe('UTC−05:30')
    expect(formatOffset(20_700)).toBe('UTC+05:45')
  })

  it('writes durations with minutes and seconds, and hours when there are any', () => {
    expect(formatDuration(0)).toBe('0:00')
    expect(formatDuration(5_400)).toBe('0:05')
    expect(formatDuration(754_000)).toBe('12:34')
    expect(formatDuration(3_723_000)).toBe('1:02:03')
  })

  it('writes sizes in decimal units', () => {
    overwriteGetLocale(() => 'en')
    expect(formatBytes(0)).toBe('0 byte')
    expect(formatBytes(999)).toBe('999 byte')
    expect(formatBytes(1_000)).toBe('1 kB')
    expect(formatBytes(3_245_000)).toBe('3.2 MB')
    expect(formatBytes(4.2e15)).toBe('4,200 TB')
    overwriteGetLocale(() => 'de')
    expect(formatBytes(3_245_000)).toBe('3,2 MB')
  })

  it('writes coordinates as signed degrees', () => {
    overwriteGetLocale(() => 'en')
    expect(formatCoordinates(47.5596, -7.588_612_3)).toBe('47.5596°, -7.58861°')
    overwriteGetLocale(() => 'de')
    expect(formatCoordinates(-33.86, 151.2)).toBe('-33,86°, 151,2°')
  })

  it('names countries and places in the interface language', () => {
    overwriteGetLocale(() => 'en')
    expect(formatCountry('DE')).toBe('Germany')
    expect(formatCountry('XK')).toBe('Kosovo')
    expect(formatPlace({ city: 'Munich', region: 'Bavaria', countryCode: 'DE' })).toBe('Munich, Bavaria, Germany')
    expect(formatPlace({ city: 'Vienna', region: 'Vienna', countryCode: 'AT' })).toBe('Vienna, Austria')
    expect(formatPlace({ city: 'Zürich', region: 'Zurich', countryCode: 'CH' })).toBe('Zürich, Switzerland')
    expect(formatPlace({ city: 'Suva', region: null, countryCode: 'FJ' })).toBe('Suva, Fiji')
    expect(formatPlaceArea({ city: 'Munich', region: 'Bavaria', countryCode: 'DE' })).toBe('Bavaria, Germany')
    overwriteGetLocale(() => 'de')
    expect(formatCountry('DE')).toBe('Deutschland')
    expect(formatPlace({ city: 'Basel', region: 'Basel-City', countryCode: 'CH' })).toBe('Basel, Basel-City, Schweiz')
    const munich = { city: 'Munich', region: 'Bavaria', de: { city: 'München', region: 'Bayern' }, countryCode: 'DE' }
    expect(formatPlace(munich)).toBe('München, Bayern, Deutschland')
    expect(formatPlace(munich, 'en')).toBe('Munich, Bavaria, Germany')
    const vienna = { city: 'Vienna', region: 'Vienna', de: { city: 'Wien', region: 'Wien' }, countryCode: 'AT' }
    expect(formatPlace(vienna)).toBe('Wien, Österreich')
  })

  it('keeps a code no language names', () => {
    overwriteGetLocale(() => 'en')
    expect(formatCountry('AA')).toBe('AA')
  })

  it('writes days as one date, or as the range they span', () => {
    // CLDR sets the dash off with thin spaces.
    const range = (first: string, last: string) => formatDayRange(first, last).replaceAll(/\s/g, ' ')
    overwriteGetLocale(() => 'en')
    expect(range('2024-02-28', '2024-02-28')).toBe('February 28, 2024')
    expect(range('2024-02-28', '2024-02-29')).toBe('February 28 – 29, 2024')
    overwriteGetLocale(() => 'de')
    expect(range('2024-02-28', '2024-02-28')).toBe('28. Februar 2024')
    expect(range('2024-02-28', '2024-02-29')).toBe('28.–29. Februar 2024')
  })

  it('writes times in a video to the tenth of a second', () => {
    overwriteGetLocale(() => 'en')
    expect(formatTenths(0)).toBe('0:00.0')
    expect(formatTenths(5_260)).toBe('0:05.3')
    expect(formatTenths(59_960)).toBe('1:00.0')
    expect(formatTenths(3_723_900)).toBe('1:02:03.9')
    expect(formatSeconds(420)).toBe('0.4 sec')
    overwriteGetLocale(() => 'de')
    expect(formatTenths(5_260)).toBe('0:05,3')
  })
})
