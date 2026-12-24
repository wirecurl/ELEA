import { afterEach, describe, expect, it } from 'vitest'

import { getLocale, overwriteGetLocale } from '@/paraglide/runtime'
import { bucket } from '@/test/timeline'

import { monthDetail } from './labels'

const originalGetLocale = getLocale

describe('monthDetail', () => {
  afterEach(() => overwriteGetLocale(originalGetLocale))

  it('names the places of a month in the interface language', () => {
    const month = bucket('2024-06', 3, {
      places: ['Munich', 'Vienna'],
      morePlaces: 1,
      de: { places: ['Wien', 'München'], morePlaces: 2 },
    })
    overwriteGetLocale(() => 'en')
    expect(monthDetail(month)).toBe('Munich, Vienna, and 1 more place · 3 items')
    overwriteGetLocale(() => 'de')
    expect(monthDetail(month)).toBe('Wien, München und 2 weitere Orte · 3 Objekte')
    expect(monthDetail(bucket('2024-06', 3, { places: ['Basel'] }))).toBe('Basel · 3 Objekte')
  })
})
