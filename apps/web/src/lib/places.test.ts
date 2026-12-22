import { afterEach, describe, expect, it } from 'vitest'

import type { PlaceSummary } from '@/lib/api/schema.gen'
import { getLocale, overwriteGetLocale } from '@/paraglide/runtime'

import { byCountry } from './places'

const originalGetLocale = getLocale

const at = (id: number, city: string, countryCode: string): PlaceSummary => ({
  place: { id, city, region: null, countryCode, latitude: 0, longitude: 0 },
  assetCount: 1,
  coverAssetId: `cover-${id}`,
})

describe('byCountry', () => {
  afterEach(() => overwriteGetLocale(originalGetLocale))

  const places = [at(1, 'Basel', 'CH'), at(2, 'Vienna', 'AT'), at(3, 'Munich', 'DE'), at(4, 'Zurich', 'CH')]

  it('groups the places by country in the order given, the countries by their name', () => {
    overwriteGetLocale(() => 'en')
    expect(byCountry(places).map(({ name, places }) => [name, places.map(({ place }) => place.city)])).toEqual([
      ['Austria', ['Vienna']],
      ['Germany', ['Munich']],
      ['Switzerland', ['Basel', 'Zurich']],
    ])
  })

  it('sorts the countries as the interface language does', () => {
    overwriteGetLocale(() => 'de')
    expect(byCountry(places).map(({ code, name }) => [code, name])).toEqual([
      ['DE', 'Deutschland'],
      ['AT', 'Österreich'],
      ['CH', 'Schweiz'],
    ])
  })

  it('has no countries without places', () => {
    expect(byCountry([])).toEqual([])
  })
})
