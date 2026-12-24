import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { PlaceSummary } from '@/lib/api/schema.gen'
import { formatCoordinates, formatMonth, formatPlace, formatPlaceArea } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { baseLocale, setLocale } from '@/paraglide/runtime'
import { json, mockApi } from '@/test/api'
import { chooseLibrary, libraryFilter, me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void
let restoreHeight: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  // The map measures its height as well; happy-dom lays nothing out.
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientHeight')
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 600 })
  restoreHeight = () => {
    if (original) Object.defineProperty(HTMLElement.prototype, 'clientHeight', original)
  }
})

afterEach(() => {
  restoreWidth()
  restoreHeight()
  vi.unstubAllGlobals()
  localStorage.clear()
  void setLocale(baseLocale, { reload: false })
})

const DARK = '(prefers-color-scheme: dark)'
const DENSE = '(min-resolution: 1.01dppx)'

/** Has the browser answer these media queries so, and no other; the returned call changes the answers. */
function withMedia(answers: Record<string, boolean>) {
  type Listener = (event: { matches: boolean }) => void
  const listeners = new Map<Listener, string>()
  const matches = (query: string) => answers[query] ?? false
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: matches(query),
    addEventListener: (_: string, listener: Listener) => listeners.set(listener, query),
    removeEventListener: (_: string, listener: Listener) => listeners.delete(listener),
  }))
  return (next: Record<string, boolean>) => {
    answers = next
    for (const [listener, query] of listeners) listener({ matches: matches(query) })
  }
}

const at = (
  id: number,
  city: string,
  region: string | null,
  countryCode: string,
  assetCount: number,
  cover: string,
  [latitude, longitude]: [number, number],
) =>
  ({
    place: { id, city, region, countryCode, latitude, longitude },
    assetCount,
    coverAssetId: cover,
  }) satisfies PlaceSummary

const basel = at(2_661_604, 'Basel', 'Basel-City', 'CH', 3, 'a', [47.5596, 7.5886])
const munich = at(2_867_714, 'Munich', 'Bavaria', 'DE', 2, 'm', [48.1351, 11.582])
const zurich = at(2_657_896, 'Zürich', 'Zurich', 'CH', 1, 'z', [47.3769, 8.5417])
const here = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]

function placesApi(overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/places?scope=all': () => json(200, [basel, munich, zurich]),
    [`GET /api/timeline/buckets?scope=all&place=${basel.place.id}`]: () => json(200, [bucket('2024-06', 2)]),
    [`GET /api/timeline?scope=all&place=${basel.place.id}&month=2024-06&offset=0&limit=2000`]: () => json(200, here),
    'GET /api/assets/a': () => json(200, detail(here[0] ?? entry('a', '2024-06'))),
    'GET /api/assets/b': () => json(200, detail(here[1] ?? entry('b', '2024-06'))),
    ...overrides,
  })
}

const card = async (city: string) => (await screen.findByText(city)).closest('li') ?? document.body
const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)

describe('places as a grid', () => {
  beforeEach(() => localStorage.setItem('elea-places-layout', 'grid'))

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
    expect(libraryFilter(m.library_both())).toBeNull()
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

    await user.click(screen.getByRole('link', { name: m.place_back() }))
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
    const { router, user } = renderApp('/places?scope=shared')

    await user.click(within(await card('Basel')).getByRole('link'))

    expect(await screen.findByText(m.place_empty_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    await chooseLibrary(user, m.library_shared(), m.library_personal())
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

describe('places on a map', () => {
  const map = async () => screen.findByRole('region', { name: m.places_map_label() })
  const markers = async () =>
    within(await map())
      .getAllByRole('button')
      .map((button) => button.getAttribute('aria-label'))

  it('opens on a map of the places, credited, and remembers the grid once chosen', async () => {
    placesApi()
    const { user } = renderApp('/places')

    await waitFor(async () => expect((await markers()).join(' ')).toMatch(/Basel.*Munich|Munich.*Basel/))
    expect((await markers()).join(' ')).toContain('Zürich')
    expect(screen.getByRole('button', { name: /^© OpenMapTiles © OpenStreetMap/ })).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.places_show_grid() }))
    expect(await screen.findByRole('region', { name: 'Switzerland' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: m.places_map_label() })).toBeNull()
    cleanup()

    renderApp('/places')
    expect(await screen.findByRole('region', { name: 'Switzerland' })).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.places_show_map() }))
    expect(await map()).toBeTruthy()
    expect(localStorage.getItem('elea-places-layout')).toBeNull()
  })

  it('says whose the map is without asking, and all about it in a small window', async () => {
    placesApi()
    const { user } = renderApp('/places')
    const credit = await screen.findByRole('button', { name: `© OpenMapTiles © OpenStreetMap ${m.places_map_about()}` })
    expect(screen.queryByRole('link', { name: m.places_map_osm() })).toBeNull()

    credit.focus()
    await user.keyboard('{Enter}')
    const about = within(await screen.findByRole('dialog', { name: m.places_map_about() }))
    const links = about.getAllByRole('link').map((link) => [link.textContent, link.getAttribute('href')])
    expect(links).toEqual([
      [m.places_map_osm(), 'https://www.openstreetmap.org/copyright'],
      ['© OpenMapTiles', 'https://openmaptiles.org/'],
      ['OpenFreeMap', 'https://openfreemap.org/'],
      ['GeoNames', 'https://www.geonames.org/'],
      ['CC BY 4.0', 'https://creativecommons.org/licenses/by/4.0/'],
    ])

    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(document.activeElement).toBe(credit)
  })

  const credit = () => screen.getByRole('button', { name: `© OpenMapTiles © OpenStreetMap ${m.places_map_about()}` })
  const folded = () => credit().hasAttribute('data-folded')

  it('folds the name of the map up only once the user moves it, until it opens again', async () => {
    placesApi()
    const { user } = renderApp('/places')
    await waitFor(async () => expect((await markers()).length).toBeGreaterThan(0))
    expect(folded()).toBe(false)

    fireEvent.pointerDown(await map())
    restoreWidth()
    restoreWidth = withLayoutWidth(300)
    fireEvent(window, new Event('resize'))
    await new Promise((done) => requestAnimationFrame(done))
    expect(folded()).toBe(false)

    await user.click(screen.getByRole('button', { name: m.places_map_zoom_in() }))
    await waitFor(() => expect(folded()).toBe(true))

    await user.click(screen.getByRole('button', { name: m.places_show_grid() }))
    await user.click(await screen.findByRole('button', { name: m.places_show_map() }))
    await map()
    expect(folded()).toBe(false)
  })

  it('folds the name up for the arrow keys', async () => {
    placesApi()
    renderApp('/places')
    await waitFor(async () => expect((await markers()).length).toBeGreaterThan(0))
    const area = await map()
    area.focus()
    expect(folded()).toBe(false)
    fireEvent.keyDown(area, { keyCode: 39 })
    await waitFor(() => expect(folded()).toBe(true))
  })

  it('keeps the credits open and the focus as the name folds up', async () => {
    placesApi()
    const { user } = renderApp('/places')
    await waitFor(async () => expect((await markers()).length).toBeGreaterThan(0))
    const area = await map()
    const button = credit()
    button.focus()
    await user.keyboard('{Enter}')
    await screen.findByRole('dialog', { name: m.places_map_about() })
    expect(folded()).toBe(false)

    // The wheel of happy-dom has no position.
    const wheel = new MouseEvent('wheel', { clientX: 200, clientY: 200, bubbles: true })
    fireEvent(area, Object.assign(wheel, { deltaY: -200, deltaMode: 0 }))
    await waitFor(() => expect(button.hasAttribute('data-folded')).toBe(true))
    expect(screen.getByRole('dialog', { name: m.places_map_about() })).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(document.activeElement).toBe(button)
    expect(credit()).toBe(button)
  })

  it('ends the world in its background where its tiles end, and stays a map of Leaflet', async () => {
    placesApi()
    const { user } = renderApp('/places?lat=0&lng=8&zoom=1')
    const area = await map()
    const world = () => {
      const style = area.parentElement?.style
      return ['--map-north', '--map-south'].map((edge) => Number.parseFloat(style?.getPropertyValue(edge) ?? ''))
    }
    const height = () => {
      const [north, south] = world()
      return Math.round(south - north)
    }
    await waitFor(() => expect(height()).toBe(512))
    const [north] = world()
    area.focus()
    fireEvent.keyDown(area, { keyCode: 40 })
    await waitFor(() => expect(world()[0]).toBeLessThan(north))
    expect(height()).toBe(512)
    await user.click(screen.getByRole('button', { name: m.places_map_zoom_in() }))
    await waitFor(() => expect(height()).toBe(1024))
    expect(area.classList.contains('leaflet-container')).toBe(true)
  })

  /** How the tiles on the map were asked for, each way once. */
  const askedFor = async () => {
    const tiles = [...(await map()).querySelectorAll<HTMLImageElement>('img.leaflet-tile')]
    return [...new Set(tiles.map((tile) => tile.src.replace(/^.*\/api\/map\/tiles\/\d+\/\d+\/\d+/, '')))]
  }

  it.each([
    ['en', 'light', 1],
    ['en', 'dark', 2],
    ['de', 'light', 2],
    ['de', 'dark', 1],
  ] as const)('asks for tiles in the language %s, %s and at scale %i', async (language, theme, scale) => {
    void setLocale(language, { reload: false })
    withMedia({ [DARK]: theme === 'dark', [DENSE]: scale === 2 })
    placesApi()
    renderApp('/places')
    await waitFor(async () => expect(await askedFor()).toEqual([`?theme=${theme}&language=${language}&scale=${scale}`]))
  })

  it('changes its tiles with the theme and the screen while it is open, and nothing else', async () => {
    const setMedia = withMedia({ [DARK]: false, [DENSE]: false })
    placesApi()
    const { router } = renderApp('/places?lat=47&lng=8&zoom=7')
    await waitFor(async () => expect(await askedFor()).toEqual(['?theme=light&language=en&scale=1']))
    const [area, before] = [await map(), await markers()]
    fireEvent.pointerDown(area)

    act(() => setMedia({ [DARK]: true, [DENSE]: false }))
    await waitFor(async () => expect(await askedFor()).toEqual(['?theme=dark&language=en&scale=1']))
    act(() => setMedia({ [DARK]: true, [DENSE]: true }))
    await waitFor(async () => expect(await askedFor()).toEqual(['?theme=dark&language=en&scale=2']))

    expect(await map()).toBe(area)
    expect(await markers()).toEqual(before)
    expect(router.state.location.search).toMatchObject({ lat: 47, lng: 8, zoom: 7 })
    expect(folded()).toBe(false)
  })

  it('opens a place from its marker and comes back to the map as it was', async () => {
    placesApi()
    const { router, user } = renderApp('/places?lat=47.5&lng=9&zoom=9')
    const label = `Basel · ${m.timeline_count({ count: 3, shown: '3' })}`

    await user.click(await within(await map()).findByRole('button', { name: label }))
    await waitFor(() => expect(router.state.location.pathname).toBe(`/places/${basel.place.id}`))
    expect(await screen.findByRole('heading', { level: 2, name: 'Basel' })).toBeTruthy()

    await user.click(screen.getByRole('link', { name: m.place_back() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/places'))
    expect(router.state.location.search).toEqual({ lat: 47.5, lng: 9, zoom: 9 })
    expect(await within(await map()).findByRole('button', { name: label })).toBeTruthy()
  })

  it('zooms into places that share a marker until they part, and writes the view into the address', async () => {
    placesApi()
    const { router, user } = renderApp('/places?lat=47.5&lng=9&zoom=4')

    const shared = await within(await map()).findByRole('button', { name: /^Basel, Munich, and Zürich · / })
    await user.click(shared)

    await waitFor(() => expect(router.state.location.search.zoom).toBeGreaterThan(4))
    expect(router.state.location.pathname).toBe('/places')
    await waitFor(async () =>
      expect(await markers()).toContain(`Munich · ${m.timeline_count({ count: 2, shown: '2' })}`),
    )
  })

  it('shows neither map nor switch while no photo knows where it was taken', async () => {
    placesApi({ 'GET /api/places?scope=all': () => json(200, []) })
    renderApp('/places')

    expect(await screen.findByText(m.places_empty_title())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.places_show_grid() })).toBeNull()
    expect(screen.queryByRole('region', { name: m.places_map_label() })).toBeNull()
  })
})
