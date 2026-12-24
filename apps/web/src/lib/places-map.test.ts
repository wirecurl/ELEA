import { afterEach, describe, expect, it, vi } from 'vitest'

import type { PlaceSummary } from '@/lib/api/schema.gen'

import {
  backToPlaces,
  clusterPlaces,
  loadPlacesLayout,
  placesSearchOf,
  rememberMapView,
  savePlacesLayout,
  validatePlacesSearch,
  viewOf,
} from './places-map'

const at = (id: number, city: string, latitude: number, longitude: number, assetCount: number) =>
  ({
    place: { id, city, region: null, countryCode: 'XX', latitude, longitude },
    assetCount,
    coverAssetId: `cover-${id}`,
  }) satisfies PlaceSummary

const basel = at(1, 'Basel', 47.5596, 7.5886, 4)
const zurich = at(2, 'Zürich', 47.3769, 8.5417, 9)
const munich = at(3, 'Munich', 48.1351, 11.582, 2)
const fiji = at(4, 'Suva', -18.1416, 178.4419, 1)
const samoa = at(5, 'Apia', -13.8333, -171.7667, 3)

const cities = (clusters: ReturnType<typeof clusterPlaces>) =>
  clusters.map((cluster) => cluster.places.map(({ place }) => place.city))

afterEach(() => {
  localStorage.clear()
  vi.restoreAllMocks()
  rememberMapView('all', undefined)
})

describe('clusterPlaces', () => {
  it('lets the most photographed place lead and counts what its marker stands for', () => {
    const clusters = clusterPlaces([basel, zurich, munich], 4, 64)

    expect(cities(clusters)).toEqual([['Zürich', 'Basel', 'Munich']])
    expect(clusters[0]?.assetCount).toBe(15)
  })

  it('parts places as the map zooms in', () => {
    expect(cities(clusterPlaces([basel, zurich, munich], 6, 64))).toEqual([['Zürich', 'Basel'], ['Munich']])
    expect(cities(clusterPlaces([basel, zurich, munich], 8, 64))).toEqual([['Zürich'], ['Basel'], ['Munich']])
    expect(cities(clusterPlaces([basel, zurich, munich], 8.9, 64))).toEqual(
      cities(clusterPlaces([basel, zurich, munich], 8, 64)),
    )
  })

  it('groups places across the antimeridian the short way round', () => {
    expect(cities(clusterPlaces([fiji, samoa], 2, 64))).toEqual([['Apia', 'Suva']])
    expect(cities(clusterPlaces([fiji, samoa], 6, 64))).toEqual([['Apia'], ['Suva']])
  })

  it('has nothing to group without places', () => {
    expect(clusterPlaces([], 3, 64)).toEqual([])
  })
})

describe('the view of the map in the address', () => {
  it('takes a whole view, its zoom level as a whole number', () => {
    expect(validatePlacesSearch({ scope: 'shared', lat: 47.5, lng: -7.25, zoom: 6.4 })).toEqual({
      scope: 'shared',
      lat: 47.5,
      lng: -7.25,
      zoom: 6,
    })
    expect(validatePlacesSearch({ lat: -90, lng: 180, zoom: 19 })).toEqual({ lat: -90, lng: 180, zoom: 19 })
  })

  it('drops a view that is partial, out of range or not numbers', () => {
    for (const search of [
      { lat: 47.5, lng: 7.5 },
      { lat: 91, lng: 7.5, zoom: 6 },
      { lat: 47.5, lng: -181, zoom: 6 },
      { lat: 47.5, lng: 7.5, zoom: 0 },
      { lat: 47.5, lng: 7.5, zoom: 20 },
      { lat: '47.5', lng: 7.5, zoom: 6 },
      { lat: Number.NaN, lng: 7.5, zoom: 6 },
    ]) {
      expect(validatePlacesSearch(search), JSON.stringify(search)).toEqual({})
    }
  })

  it('writes a view rounded and keeps the scope', () => {
    const search = placesSearchOf('personal', { lat: 47.123456789, lng: 7.987654321, zoom: 5 })

    expect(search).toEqual({ scope: 'personal', lat: 47.12346, lng: 7.98765, zoom: 5 })
    expect(viewOf(search)).toEqual({ lat: 47.12346, lng: 7.98765, zoom: 5 })
    expect(placesSearchOf('all', undefined)).toEqual({ scope: 'all' })
    expect(viewOf({ lat: 1, zoom: 2 })).toBeUndefined()
  })

  it('leads back to the view left behind, only for the same libraries', () => {
    rememberMapView('shared', { lat: 1, lng: 2, zoom: 3 })

    expect(backToPlaces('shared')).toEqual({ scope: 'shared', lat: 1, lng: 2, zoom: 3 })
    expect(backToPlaces('all')).toEqual({ scope: 'all' })
    rememberMapView('shared', undefined)
    expect(backToPlaces('shared')).toEqual({ scope: 'shared' })
  })
})

describe('the layout of the places', () => {
  it('opens on the map and remembers the grid', () => {
    expect(loadPlacesLayout()).toBe('map')
    savePlacesLayout('grid')
    expect(loadPlacesLayout()).toBe('grid')
    savePlacesLayout('map')
    expect(localStorage.length).toBe(0)
  })

  it('shows the map when storage is unavailable or holds something else', () => {
    localStorage.setItem('elea-places-layout', 'list')
    expect(loadPlacesLayout()).toBe('map')
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new DOMException('blocked', 'SecurityError')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('blocked', 'SecurityError')
    })
    expect(loadPlacesLayout()).toBe('map')
    expect(() => savePlacesLayout('grid')).not.toThrow()
  })
})
