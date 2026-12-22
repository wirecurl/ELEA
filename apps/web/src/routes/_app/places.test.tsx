import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { PlaceSummary } from '@/lib/api/schema.gen'
import { formatCoordinates, formatMonth, formatPlace, formatPlaceArea } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const at = (id: number, city: string, region: string | null, countryCode: string, assetCount: number, cover: string) =>
  ({
    place: { id, city, region, countryCode, latitude: 47.5, longitude: 7.5 },
    assetCount,
    coverAssetId: cover,
  }) satisfies PlaceSummary

const basel = at(2_661_604, 'Basel', 'Basel-City', 'CH', 3, 'a')
const munich = at(2_867_714, 'Munich', 'Bavaria', 'DE', 2, 'm')
const zurich = at(2_657_896, 'Zürich', 'Zurich', 'CH', 1, 'z')
const here = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]

function placesApi(overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/places?scope=all': () => json(200, [basel, munich, zurich]),
    [`GET /api/timeline/buckets?scope=all&place=${basel.place.id}`]: () => json(200, [{ month: '2024-06', count: 2 }]),
    [`GET /api/timeline?scope=all&place=${basel.place.id}&month=2024-06`]: () => json(200, here),
    'GET /api/assets/a': () => json(200, detail(here[0] ?? entry('a', '2024-06'))),
    'GET /api/assets/b': () => json(200, detail(here[1] ?? entry('b', '2024-06'))),
    ...overrides,
  })
}

const card = async (city: string) => (await screen.findByText(city)).closest('li') ?? document.body
const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)

describe('places', () => {
  it('shows the places by country with their cover and count, and where their names come from', async () => {
    placesApi()
    renderApp('/places')

    const countries = await screen.findAllByRole('heading', { level: 2 })
    expect(countries.map((heading) => heading.textContent)).toEqual(['Germany', 'Switzerland'])
    const switzerland = screen.getByRole('region', { name: 'Switzerland' })
    expect(
      within(switzerland)
        .getAllByRole('link')
        .map((link) => link.textContent),
    ).toEqual([expect.stringContaining('Basel'), expect.stringContaining('Zürich')])
    const first = await card('Basel')
    expect(within(first).getByText(`Basel-City · ${m.timeline_count({ count: 3, shown: '3' })}`)).toBeTruthy()
    expect(first.querySelector('img')?.getAttribute('src')).toBe('/api/assets/a/thumbnail')
    expect(within(await card('Zürich')).getByText(m.timeline_count({ count: 1, shown: '1' }))).toBeTruthy()
    expect(screen.getByRole('link', { name: 'GeoNames' }).getAttribute('href')).toBe('https://www.geonames.org/')
    expect(screen.getByRole('link', { name: 'CC BY 4.0' }).getAttribute('href')).toBe(
      'https://creativecommons.org/licenses/by/4.0/',
    )
    expect(screen.queryByRole('group', { name: m.scope_label() })).toBeNull()
  })

  it('says when no photo knows where it was taken yet', async () => {
    placesApi({ 'GET /api/places?scope=all': () => json(200, []) })
    renderApp('/places')

    expect(await screen.findByText(m.places_empty_title())).toBeTruthy()
    expect(screen.queryByRole('link', { name: 'GeoNames' })).toBeNull()
  })

  it('opens a place in the timeline grid, and its assets in a viewer over it', async () => {
    const calls = placesApi()
    const { router, user } = renderApp('/places')

    await user.click(within(await card('Basel')).getByRole('link'))

    expect(await screen.findByRole('heading', { level: 2, name: 'Basel' })).toBeTruthy()
    expect(router.state.location.pathname).toBe(`/places/${basel.place.id}`)
    expect(
      screen.getByText(`${formatPlaceArea(basel.place)} · ${m.timeline_count({ count: 3, shown: '3' })}`),
    ).toBeTruthy()
    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
    await waitFor(() => expect(tile('b')).toBeTruthy())
    await user.click(tile('a') ?? document.body)
    await waitFor(() => expect(router.state.location.pathname).toBe(`/places/${basel.place.id}/a`))
    await screen.findByRole('dialog')
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/places/${basel.place.id}/b`))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/places/${basel.place.id}`))
    expect(calls.map((call) => call.path)).not.toContain('/api/timeline/buckets?scope=all')

    await user.click(screen.getByRole('button', { name: m.place_back() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/places'))
  }, 10_000)

  it('keeps the library chosen from the places to the timeline of one', async () => {
    const calls = placesApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/places?scope=shared': () => json(200, [basel]),
      [`GET /api/timeline/buckets?scope=shared&place=${basel.place.id}`]: () => json(200, []),
      [`GET /api/timeline/buckets?scope=personal&place=${basel.place.id}`]: () => json(200, []),
      'GET /api/places?scope=personal': () => json(200, []),
    })
    const { router, user } = renderApp('/places')

    await user.click(await screen.findByRole('button', { name: m.scope_shared() }))
    await waitFor(() => expect(screen.queryByText('Munich')).toBeNull())
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    await user.click(within(await card('Basel')).getByRole('link'))

    expect(await screen.findByText(m.place_empty_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    await user.click(screen.getByRole('button', { name: m.scope_personal() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ scope: 'personal' }))
    expect(router.state.location.pathname).toBe(`/places/${basel.place.id}`)
    expect(calls.map((call) => call.path)).toContain(`/api/timeline/buckets?scope=personal&place=${basel.place.id}`)
  })

  it('says an address that names no place leads nowhere', async () => {
    placesApi()
    for (const path of ['/places/Basel', '/places/01', '/places/4294967296']) {
      renderApp(path)
      expect(await screen.findByText(m.place_not_found_title())).toBeTruthy()
      cleanup()
    }
  })

  it('names the place in the info panel, and only the coordinates where there is none', async () => {
    const located = { latitude: 47.5596, longitude: 7.5886, altitude: null }
    placesApi({
      'GET /api/assets/a': () =>
        json(200, detail(entry('a', '2024-06', 20), { location: located, place: basel.place })),
      'GET /api/assets/b': () => json(200, detail(entry('b', '2024-06', 10), { location: located, place: null })),
    })
    const { user } = renderApp(`/places/${basel.place.id}/a`)
    await screen.findByRole('dialog')

    await user.keyboard('i')
    const info = await screen.findByRole('complementary', { name: m.viewer_info() })
    expect(await within(info).findByText(formatPlace(basel.place))).toBeTruthy()
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(within(info).queryByText(formatPlace(basel.place))).toBeNull())
    expect(within(info).getByText(formatCoordinates(47.5596, 7.5886))).toBeTruthy()
  })
})
