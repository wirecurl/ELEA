import { afterEach, describe, expect, it } from 'vitest'

import { getLocale, overwriteGetLocale } from '@/paraglide/runtime'

import { formatDate, formatDateTime } from './format'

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
  })
})
