import { describe, expect, it, vi } from 'vitest'

import type { Capture } from '@/lib/api/schema.gen'

import {
  type CaptureChange,
  captureCommand,
  capturesOf,
  changed,
  formatTimeOfDay,
  isPlausible,
  matchesOffset,
  offsetOptions,
  parseTimeOfDay,
  sharedOffset,
} from './capture-time'

const locale = vi.hoisted(() => ({ current: 'en' }))
vi.mock('@/paraglide/runtime', async (load) => ({ ...(await load<object>()), getLocale: () => locale.current }))

const NOW = Date.UTC(2026, 11, 22, 12)

const taken = (local: string, offsetSeconds: number | null = 3600): Capture => ({
  local,
  offsetSeconds,
  source: offsetSeconds === null ? 'local' : 'offset',
})
const shift = (seconds: number): CaptureChange => ({ type: 'shift', seconds })
const DAY = 86_400

describe('a shift', () => {
  it.each([
    ['across a year', '2023-12-31T23:30:00.000000000', 3600, '2024-01-01T00:30:00.000000000'],
    ['back across a year', '2024-01-01T00:30:00.000000000', -3600, '2023-12-31T23:30:00.000000000'],
    ['onto a leap day', '2024-02-28T12:00:00.000000000', DAY, '2024-02-29T12:00:00.000000000'],
    ['past February where there is no leap day', '2023-02-28T12:00:00.000000000', DAY, '2023-03-01T12:00:00.000000000'],
    // Berlin and New York skip an hour on these nights; the wall clock is shifted, not an instant.
    ['into a daylight-saving gap', '2024-03-31T01:30:00.000000000', 3600, '2024-03-31T02:30:00.000000000'],
    ['over a daylight-saving gap', '2024-03-10T00:30:00.000000000', 3 * 3600, '2024-03-10T03:30:00.000000000'],
    ['keeping the fraction', '2024-05-01T12:34:56.500000001', 1, '2024-05-01T12:34:57.500000001'],
  ])('goes %s', (_, from, seconds, to) => {
    expect(changed(taken(from), shift(seconds), NOW)).toEqual({ local: to, offsetSeconds: 3600 })
  })

  it('keeps an unknown offset unknown, and leaves what has no time', () => {
    const local = '2024-05-01T12:00:00.000000000'
    expect(changed(taken(local, null), shift(60), NOW)?.offsetSeconds).toBeNull()
    expect(changed(null, shift(60), NOW)).toBeUndefined()
  })

  it('is refused out of the years photos can be from', () => {
    const local = '2024-05-01T12:00:00.000000000'
    expect(changed(taken(local), shift(3 * 365 * DAY), NOW)).toBeUndefined()
    expect(changed(taken(local), shift(-300 * 365 * DAY), NOW)).toBeUndefined()
    expect(changed(taken(local), shift(Number.MAX_SAFE_INTEGER), NOW)).toBeUndefined()
  })
})

describe('a set time', () => {
  it('is taken from 1800 to tomorrow', () => {
    expect(isPlausible('1799-12-31T23:59:59', NOW)).toBe(false)
    expect(isPlausible('1800-01-01T00:00:00', NOW)).toBe(true)
    expect(isPlausible('2026-12-23T12:00:00', NOW)).toBe(true)
    expect(isPlausible('2026-12-23T12:00:01', NOW)).toBe(false)
  })

  it('also dates what had no time', () => {
    const moment = { local: '1987-06-01T12:00:00.000000000', offsetSeconds: null }
    expect(changed(null, { type: 'set', moment }, NOW)).toEqual(moment)
    expect(captureCommand({ type: 'set', moment }, ['a'])).toEqual({
      type: 'setCaptureTime',
      assetIds: ['a'],
      ...moment,
    })
  })
})

it('changes the offset without moving the wall clock', () => {
  const local = '2024-05-01T12:34:56.500000000'
  expect(changed(taken(local), { type: 'offset', offsetSeconds: 7 * 3600 }, NOW)).toEqual({
    local,
    offsetSeconds: 7 * 3600,
  })
})

it('orders captures and finds the offset they share', () => {
  const [early, late] = [taken('1999-01-01T00:00:00.000000000'), taken('2024-05-01T12:00:00.000000000')]
  expect(
    capturesOf([
      { id: 'a', capture: late },
      { id: 'b', capture: null },
      { id: 'c', capture: early },
    ]),
  ).toEqual([early, late])
  expect(sharedOffset([early, late])).toBe(3600)
  expect(sharedOffset([early, taken(late.local, null)])).toBeNull()
  expect(sharedOffset([])).toBeNull()
})

describe('a time of day', () => {
  it.each([
    ['14:05', '14:05:00'],
    [' 9:05 ', '09:05:00'],
    ['14.05.30', '14:05:30'],
    ['2:05 pm', '14:05:00'],
    ['12:00 AM', '00:00:00'],
    ['12:30 p.m.', '12:30:00'],
    ['24:00', undefined],
    ['13:00 pm', undefined],
    ['0:30 am', undefined],
    ['12:60', undefined],
    ['12:5', undefined],
    ['noon', undefined],
    ['', undefined],
  ])('reads %j as %s', (text, time) => {
    expect(parseTimeOfDay(text)).toBe(time)
  })

  it.each(['de', 'en'])('reads what it writes in %s', (language) => {
    locale.current = language
    for (const time of ['00:00:00', '09:05:07', '12:00:00', '23:59:59']) {
      expect(parseTimeOfDay(formatTimeOfDay(time))).toBe(time)
    }
    expect(formatTimeOfDay('14:05:00')).toMatch(language === 'de' ? /^14:05$/ : /^2:05\sPM$/)
    locale.current = 'en'
  })
})

describe('the offsets to choose from', () => {
  const labelOf = (day: string, hours: number) =>
    offsetOptions(day, null).find((option) => option.value === hours * 3600)?.label

  it('names the zones by the season of the photos', () => {
    expect(labelOf('2024-07-01', 2)).toContain('Central European Summer Time')
    expect(labelOf('2024-01-01', 1)).toContain('Central European Standard Time')
    expect(labelOf('2024-01-01', 5.75)).toContain('Nepal Time')
  })

  it('lists each once in order, with one the photos have added', () => {
    const values = offsetOptions('2024-07-01', 4567).map((option) => option.value)
    expect(values).toEqual([...new Set(values)].sort((a, b) => a - b))
    expect(values).toContain(4567)
    expect(values).toContain(14 * 3600)
    expect(values).toContain(-3.5 * 3600)
  })

  it('knows no offsets by the sun for old photos', () => {
    expect(offsetOptions('1890-07-01', null).every((option) => option.value % 900 === 0)).toBe(true)
  })

  it('is found by number and by name', () => {
    const found = (query: string) =>
      offsetOptions('2024-07-01', null)
        .filter((option) => matchesOffset(option, query))
        .map((option) => option.value / 3600)
    expect(found('+7')).toEqual([7])
    expect(found('UTC+7')).toEqual([7])
    expect(found('-02:30')).toEqual([-2.5])
    expect(found('indochina')).toEqual([7])
    expect(found('nowhere')).toEqual([])
  })
})
