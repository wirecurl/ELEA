import { afterEach, describe, expect, it } from 'vitest'

import type { PlaceSummary } from '@/lib/api/schema.gen'
import { getLocale, overwriteGetLocale } from '@/paraglide/runtime'

import { byCountry, placeOptions } from './places'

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

  it('sorts places with as many photos by the name they are shown with', () => {
    const two = [
      { ...at(1, 'Aachen', 'DE'), assetCount: 1 },
      { ...at(2, 'Munich', 'DE'), assetCount: 1 },
      { ...at(3, 'Zwickau', 'DE'), assetCount: 2 },
      { ...at(4, 'Nuremberg', 'DE'), assetCount: 1 },
    ]
    const [, , , nuremberg] = two
    if (nuremberg) nuremberg.place.de = { city: 'Ahausen', region: null }
    const ids = () => byCountry(two).flatMap(({ places }) => places.map(({ place }) => place.id))
    overwriteGetLocale(() => 'en')
    expect(ids()).toEqual([3, 1, 2, 4])
    overwriteGetLocale(() => 'de')
    expect(ids()).toEqual([3, 1, 4, 2])
  })

  it('has no countries without places', () => {
    expect(byCountry([])).toEqual([])
  })
})

describe('placeOptions', () => {
  afterEach(() => overwriteGetLocale(originalGetLocale))

  it('shows a place in the interface language and finds it in every one', () => {
    overwriteGetLocale(() => 'de')
    const munich = at(3, 'Munich', 'DE')
    munich.place = { ...munich.place, region: 'Bavaria', de: { city: 'München', region: 'Bayern' } }
    const [option] = placeOptions([munich])
    expect(option).toMatchObject({ value: 3, label: 'München, Bayern, Deutschland' })
    expect(option?.foundBy.split('\n').sort()).toEqual(['Munich, Bavaria, Germany', 'München, Bayern, Deutschland'])
  })
})
