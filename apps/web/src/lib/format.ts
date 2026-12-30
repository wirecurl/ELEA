import type { Place } from '@/lib/api/schema.gen'
import { getLocale, type Locale } from '@/paraglide/runtime'

/** A date and time from the API, such as "22 Dec 2026, 14:05", in the interface language. */
export const formatDateTime = (iso: string) =>
  new Intl.DateTimeFormat(getLocale(), { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(iso))

/** Like {@link formatDateTime} with the second, where two within a minute must be told apart. */
export const formatExactTime = (iso: string) =>
  new Intl.DateTimeFormat(getLocale(), { dateStyle: 'medium', timeStyle: 'medium' }).format(new Date(iso))

/** A date from the API, such as "22 Dec 2026", in the interface language. */
export const formatDate = (iso: string) =>
  new Intl.DateTimeFormat(getLocale(), { dateStyle: 'medium' }).format(new Date(iso))

/** A wall-clock time `HH:MM` from the API, such as "3:00 AM", in the interface language. */
export const formatTime = (at: string) =>
  new Intl.DateTimeFormat(getLocale(), { timeStyle: 'short', timeZone: 'UTC' }).format(new Date(`1970-01-01T${at}Z`))

/** An hour of the day from 0 to 23, such as "3 AM", in the interface language. */
export const formatHour = (hour: number) =>
  new Intl.DateTimeFormat(getLocale(), { hour: 'numeric', timeZone: 'UTC' }).format(new Date(hour * 3_600_000))

/** Makes a formatter once per interface language; a grid labels hundreds of tiles a frame, and making one is slow. */
function perLocale<F>(make: (locale: string) => F): () => F {
  const made = new Map<string, F>()
  return () => {
    const locale = getLocale()
    let formatter = made.get(locale)
    if (!formatter) {
      formatter = make(locale)
      made.set(locale, formatter)
    }
    return formatter
  }
}

const dayFormat = perLocale((locale) => new Intl.DateTimeFormat(locale, { dateStyle: 'long', timeZone: 'UTC' }))
const monthFormat = perLocale(
  (locale) => new Intl.DateTimeFormat(locale, { month: 'long', year: 'numeric', timeZone: 'UTC' }),
)
const wallClockFormat = perLocale(
  (locale) => new Intl.DateTimeFormat(locale, { dateStyle: 'long', timeStyle: 'short', timeZone: 'UTC' }),
)
const momentFormat = perLocale(
  (locale) => new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' }),
)
const exactMomentFormat = perLocale(
  (locale) => new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'medium', timeZone: 'UTC' }),
)
const countFormat = perLocale((locale) => new Intl.NumberFormat(locale))
const listFormat = perLocale((locale) => new Intl.ListFormat(locale, { type: 'conjunction' }))
const choiceFormat = perLocale((locale) => new Intl.ListFormat(locale, { type: 'disjunction' }))

/** A wall-clock time from the API (`2024-05-01T12:34:56.500000000`) as it read where it was taken. */
const wallClock = (local: string) => new Date(`${local.slice(0, 19)}Z`)

/** A day such as `2024-05-01` as "May 1, 2024" in the interface language. */
export const formatDay = (day: string) => dayFormat().format(new Date(`${day}T00:00:00Z`))

/** The days from `first` to `last`, such as "February 28 – 29, 2024", or the one day they are. */
export const formatDayRange = (first: string, last: string) =>
  dayFormat().formatRange(new Date(`${first}T00:00:00Z`), new Date(`${last}T00:00:00Z`))

/** A month such as `2024-05` as "May 2024" in the interface language. */
export const formatMonth = (month: string) => monthFormat().format(new Date(`${month}-01T00:00:00Z`))

/** A capture time's date and time of day, as the clock read where it was taken. */
export const formatWallClock = (local: string) => wallClockFormat().format(wallClock(local))

/** A capture time in short with its offset when known, such as "May 1, 2024, 2:05 PM · UTC+02:00". */
export function formatMoment(local: string, offsetSeconds: number | null | undefined): string {
  const time = (local.slice(17, 19) === '00' ? momentFormat : exactMomentFormat)().format(wallClock(local))
  return typeof offsetSeconds === 'number' ? `${time} · ${formatOffset(offsetSeconds)}` : time
}

/** An offset from UTC in seconds, such as "UTC+02:00" or "UTC−05:30". */
export function formatOffset(seconds: number): string {
  const sign = seconds < 0 ? '−' : '+'
  const minutes = Math.round(Math.abs(seconds) / 60)
  const pad = (value: number) => String(value).padStart(2, '0')
  return `UTC${sign}${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`
}

/** A duration such as "0:05", "12:34" or "1:02:03". */
export function formatDuration(milliseconds: number): string {
  const total = Math.round(milliseconds / 1000)
  const pad = (value: number) => String(value).padStart(2, '0')
  const [hours, minutes, seconds] = [Math.floor(total / 3600), Math.floor(total / 60) % 60, total % 60]
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(seconds)}` : `${minutes}:${pad(seconds)}`
}

/** The same to the tenth of a second, such as "0:05.3". */
export function formatTenths(milliseconds: number): string {
  const tenths = Math.round(milliseconds / 100)
  const tenth = new Intl.NumberFormat(getLocale(), { minimumFractionDigits: 1 }).format((tenths % 10) / 10)
  return `${formatDuration(Math.floor(tenths / 10) * 1000)}${tenth.slice(1)}`
}

/** A short time such as "0.4 s". */
export const formatSeconds = (milliseconds: number): string =>
  new Intl.NumberFormat(getLocale(), { style: 'unit', unit: 'second', maximumFractionDigits: 1 }).format(
    milliseconds / 1000,
  )

const BYTE_UNITS = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte'] as const

/** A file size in decimal units, such as "3.2 MB". */
export function formatBytes(bytes: number): string {
  const exponent = Math.min(BYTE_UNITS.length - 1, bytes < 1000 ? 0 : Math.floor(Math.log10(bytes) / 3))
  return new Intl.NumberFormat(getLocale(), {
    style: 'unit',
    unit: BYTE_UNITS[exponent],
    unitDisplay: 'short',
    maximumFractionDigits: exponent === 0 ? 0 : 1,
  }).format(bytes / 1000 ** exponent)
}

/** Latitude and longitude in signed degrees, such as "47.5596°, −7.5886°". */
export function formatCoordinates(latitude: number, longitude: number): string {
  const degrees = new Intl.NumberFormat(getLocale(), { maximumFractionDigits: 5, signDisplay: 'negative' })
  return `${degrees.format(latitude)}°, ${degrees.format(longitude)}°`
}

/** A country by its ISO 3166 code, such as "Germany" for `DE`, in the interface language; else the code. */
export const formatCountry = (code: string, locale: Locale = getLocale()) =>
  new Intl.DisplayNames(locale, { type: 'region', fallback: 'code' }).of(code) ?? code

type PlaceName = Pick<Place, 'city' | 'region' | 'de' | 'countryCode'>

/** What `names` holds of places in the interface language: city and region of one, or the cities of a month. */
export const inLocale = <Names>(names: Names & { de?: Names | null }, locale: Locale = getLocale()): Names =>
  (locale === 'de' && names.de) || names

/** A city in the interface language, such as "Munich". */
export const formatCity = (place: Pick<Place, 'city' | 'de'>, locale: Locale = getLocale()) =>
  inLocale<{ city: string }>(place, locale).city

/** A place's region, unless it bears the city's name, as Vienna's or Zürich's (Zurich) does. */
export function regionOf(place: Pick<Place, 'city' | 'region' | 'de'>, locale: Locale = getLocale()) {
  const { city, region } = inLocale<Pick<Place, 'city' | 'region'>>(place, locale)
  return region && region.localeCompare(city, undefined, { sensitivity: 'base' }) !== 0 ? region : undefined
}

/** Where a place lies, such as "Bavaria, Germany". */
export const formatPlaceArea = (place: PlaceName, locale: Locale = getLocale()) =>
  [regionOf(place, locale), formatCountry(place.countryCode, locale)].filter(Boolean).join(', ')

/** A place such as "Munich, Bavaria, Germany". */
export const formatPlace = (place: PlaceName, locale: Locale = getLocale()) =>
  `${formatCity(place, locale)}, ${formatPlaceArea(place, locale)}`

/** A count in the interface language, such as "1,234". */
export const formatCount = (count: number) => countFormat().format(count)

/** Names such as "Ben, Cleo and Dora" in the interface language. */
export const formatList = (names: readonly string[]) => listFormat().format(names)

/** The same as a choice, such as "Ben, Cleo or Dora". */
export const formatChoice = (names: readonly string[]) => choiceFormat().format(names)
