import type { Capture, Command } from '@/lib/api/schema.gen'
import { formatOffset } from '@/lib/format'
import { getLocale } from '@/paraglide/runtime'

/** An asset as far as its capture time matters. */
export interface Dated {
  id: string
  capture?: Capture | null
}

/** A wall-clock time as the API writes it, with the UTC offset in seconds when it is known. */
export interface Moment {
  local: string
  offsetSeconds: number | null
}

/** A change of capture times: one for all, a difference in seconds, or another UTC offset for the same wall clock. */
export type CaptureChange =
  { type: 'set'; moment: Moment } | { type: 'shift'; seconds: number } | { type: 'offset'; offsetSeconds: number }

export const FIRST_YEAR = 1800
const EARLIEST = Date.UTC(FIRST_YEAR, 0, 1)
/** The server takes a wall clock up to a day ahead of UTC. */
const AHEAD = 24 * 60 * 60 * 1000

/** Reckoned as if in UTC, so no daylight-saving change of the browser gets in between. */
const millisOf = (local: string) => Date.parse(`${local.slice(0, 19)}Z`)

/** Whether the server takes a capture time: from 1800 to tomorrow. */
export function isPlausible(local: string, now: number): boolean {
  const time = millisOf(local)
  return time >= EARLIEST && time <= now + AHEAD
}

const momentOf = (capture: Capture): Moment => ({
  local: capture.local,
  offsetSeconds: capture.offsetSeconds ?? null,
})

/** What a change makes of a capture time; nothing where there is none to change or the server would refuse it. */
export function changed(capture: Capture | null | undefined, change: CaptureChange, now: number): Moment | undefined {
  if (change.type === 'set') return isPlausible(change.moment.local, now) ? change.moment : undefined
  if (!capture) return undefined
  if (change.type === 'offset') return { local: capture.local, offsetSeconds: change.offsetSeconds }
  const time = millisOf(capture.local) + change.seconds * 1000
  if (!(time >= EARLIEST && time <= now + AHEAD)) return undefined
  return { ...momentOf(capture), local: new Date(time).toISOString().slice(0, 19) + capture.local.slice(19) }
}

export function captureCommand(change: CaptureChange, assetIds: string[]): Command {
  switch (change.type) {
    case 'set':
      return { type: 'setCaptureTime', assetIds, ...change.moment }
    case 'shift':
      return { type: 'shiftCaptureTime', assetIds, seconds: change.seconds }
    case 'offset':
      return { type: 'setCaptureOffset', assetIds, offsetSeconds: change.offsetSeconds }
  }
}

type DatedAsset<A extends Dated> = A & { capture: Capture }

export const isDated = <A extends Dated>(asset: A): asset is DatedAsset<A> => asset.capture != null

/** The capture times of the assets that have one, the earliest first. */
export const capturesOf = (assets: readonly Dated[]): Capture[] =>
  assets
    .filter(isDated)
    .map((asset) => asset.capture)
    .sort((a, b) => (a.local < b.local ? -1 : a.local > b.local ? 1 : 0))

/** The offset all of the captures share, `null` when they differ or it is not known. */
export function sharedOffset(captures: readonly Capture[]): number | null {
  const offset = captures[0]?.offsetSeconds ?? null
  return captures.every((capture) => (capture.offsetSeconds ?? null) === offset) ? offset : null
}

/** A day and a time of day, split for editing: `2024-05-01` and `12:34:56`. */
export const dayOf = (local: string) => local.slice(0, 10)
export const timeOf = (local: string) => local.slice(11, 19)

/** A time of day such as `14:05:00` as the interface language writes it, "14:05" or "2:05 PM". */
export const formatTimeOfDay = (time: string) =>
  new Intl.DateTimeFormat(getLocale(), {
    timeStyle: time.endsWith(':00') ? 'short' : 'medium',
    timeZone: 'UTC',
  }).format(new Date(`1970-01-01T${time}Z`))

const TIME = /^(\d{1,2})[:.](\d{2})(?:[:.](\d{2}))?\s*(?:([ap])\.?m\.?)?$/i

/** Reads a time of day as people write it, "14:05", "14.05.30" or "2:05 pm", as `HH:MM:SS`. */
export function parseTimeOfDay(text: string): string | undefined {
  const [match, hourText, minute = '', second = '00', half] = TIME.exec(text.trim()) ?? []
  if (match === undefined) return undefined
  let hour = Number(hourText)
  if (half !== undefined) {
    if (hour < 1 || hour > 12) return undefined
    hour = (hour % 12) + (half.toLowerCase() === 'p' ? 12 : 0)
  }
  if (hour > 23 || Number(minute) > 59 || Number(second) > 59) return undefined
  return `${String(hour).padStart(2, '0')}:${minute}:${second}`
}

/** Zones that between them have every UTC offset in use, the best known first. */
const ZONES = [
  'Europe/Berlin',
  'Europe/London',
  'Europe/Athens',
  'Europe/Istanbul',
  'America/New_York',
  'America/Chicago',
  'America/Denver',
  'America/Los_Angeles',
  'America/Anchorage',
  'Pacific/Honolulu',
  'America/Halifax',
  'America/St_Johns',
  'America/Sao_Paulo',
  'America/Bogota',
  'America/La_Paz',
  'America/Noronha',
  'Atlantic/Azores',
  'Atlantic/Cape_Verde',
  'Atlantic/Reykjavik',
  'Africa/Lagos',
  'Africa/Johannesburg',
  'Africa/Nairobi',
  'Asia/Tehran',
  'Asia/Dubai',
  'Asia/Kabul',
  'Asia/Karachi',
  'Asia/Kolkata',
  'Asia/Kathmandu',
  'Asia/Dhaka',
  'Asia/Yangon',
  'Asia/Bangkok',
  'Asia/Shanghai',
  'Asia/Tokyo',
  'Australia/Darwin',
  'Australia/Brisbane',
  'Australia/Sydney',
  'Australia/Adelaide',
  'Pacific/Noumea',
  'Pacific/Auckland',
  'Pacific/Chatham',
  'Pacific/Tongatapu',
  'Pacific/Kiritimati',
  'Pacific/Marquesas',
  'Pacific/Pago_Pago',
]

const zoneName = (locale: string, zone: string, style: 'long' | 'longOffset', at: Date) =>
  new Intl.DateTimeFormat(locale, { timeZone: zone, timeZoneName: style })
    .formatToParts(at)
    .find((part) => part.type === 'timeZoneName')?.value ?? ''

function offsetOf(zone: string, at: Date): number {
  const [, sign, hours, minutes] = /([+-])(\d{2}):(\d{2})/.exec(zoneName('en', zone, 'longOffset', at)) ?? []
  const seconds = Number(hours ?? 0) * 3600 + Number(minutes ?? 0) * 60
  return sign === '-' ? -seconds : seconds
}

export interface OffsetOption {
  /** The offset in seconds. */
  value: number
  label: string
}

/** Before then, some clocks ran by the sun, such as by UTC−10:40. */
const FIRST_ZONED_YEAR = 1980
const NAMES = 2

/**
 * The UTC offsets in use in the year of `at` (`YYYY-MM-DD`), each with the zones that had it on that day, such as
 * "UTC+02:00 · Central European Summer Time". `extra` adds one the assets have.
 */
export function offsetOptions(at: string, extra: number | null): OffsetOption[] {
  const year = Math.max(Number(at.slice(0, 4)), FIRST_ZONED_YEAR)
  const day = new Date(Date.UTC(year, Number(at.slice(5, 7)) - 1, Number(at.slice(8, 10)), 12))
  const names = new Map<number, string[]>()
  const nameless = (offset: number) => {
    if (!names.has(offset)) names.set(offset, [])
  }
  for (const zone of ZONES) {
    nameless(offsetOf(zone, new Date(Date.UTC(year, 0, 1))))
    nameless(offsetOf(zone, new Date(Date.UTC(year, 6, 1))))
    const offset = offsetOf(zone, day)
    const name = zoneName(getLocale(), zone, 'long', day)
    const listed = names.get(offset) ?? []
    if (listed.length < NAMES && !listed.includes(name)) names.set(offset, [...listed, name])
  }
  if (extra !== null) nameless(extra)
  return [...names]
    .sort(([a], [b]) => a - b)
    .map(([value, zones]) => ({ value, label: [formatOffset(value), zones.join(', ')].filter(Boolean).join(' · ') }))
}

const fold = (text: string) => text.toLowerCase().replaceAll('−', '-').replaceAll(/\s+/g, ' ').trim()

/** Whether an offset is what someone looks for: "+7", "-3:30" or part of a zone's name. */
export function matchesOffset({ value, label }: OffsetOption, query: string): boolean {
  const minutes = Math.abs(value) / 60
  const rest = minutes % 60
  const short = `${value < 0 ? '-' : '+'}${Math.floor(minutes / 60)}${rest === 0 ? '' : `:${String(rest).padStart(2, '0')}`}`
  const wanted = fold(query)
  return fold(label).includes(wanted) || short.startsWith(wanted.replace(/^utc ?/, ''))
}
