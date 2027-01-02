import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  PeopleList,
  PersonSummary,
  PictureSearch,
  PlaceSummary,
  SearchProgress,
  SearchQuery,
  SearchResults,
  TimelineAsset,
} from '@/lib/api/schema.gen'
import { formatChoice, formatDay, formatList, formatPlace } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { person } from '@/test/people'
import { detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const found = [entry('a', '2024-06', 3), entry('b', '2023-01', 9), entry('c', '2024-02', 1)]
const basel: PlaceSummary = {
  place: { id: 2_661_604, city: 'Basel', region: 'Basel-City', countryCode: 'CH', latitude: 47.5, longitude: 7.6 },
  assetCount: 2,
  coverAssetId: 'a',
}

type Handlers = Parameters<typeof mockApi>[0]

const peopleList = (people: PersonSummary[]): PeopleList => ({ enabled: true, people, suggestionCount: 0 })

function searchApi(overrides: Handlers = {}, answer: (call: ApiCall) => Response = () => results()) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/places?scope=all': () => json(200, [basel]),
    'GET /api/people?scope=all': () => json(200, peopleList([])),
    'POST /api/search': answer,
    'GET /api/search/progress': () => json(200, {}),
    ...Object.fromEntries(found.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    ...overrides,
  })
}

const results = (assets = found) => json(200, { assets, total: assets.length })

const isSearch = (body: unknown): body is SearchQuery =>
  typeof body === 'object' && body !== null && 'text' in body && 'scope' in body

const searches = (calls: ApiCall[]): SearchQuery[] =>
  calls.flatMap((call) => (call.path === '/api/search' && isSearch(call.body) ? [call.body] : []))

const field = () => screen.getByRole('searchbox', { name: m.search_label() })
const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject())
const shownIds = () =>
  [...document.querySelectorAll('[data-asset-id]')].map((element) => element.getAttribute('data-asset-id'))

describe('search', () => {
  it('is reached with the slash key from anywhere and searches what was typed, in German too', async () => {
    const calls = searchApi({
      'GET /api/timeline/buckets?scope=all': () => json(200, []),
    })
    const { router, user } = renderApp('/')
    await screen.findByText(m.photos_empty_title())

    await user.keyboard('/')
    expect(document.activeElement).toBe(field())
    await user.type(field(), 'Hund am Strand{Enter}')

    await waitFor(() => expect(router.state.location.pathname).toBe('/search'))
    expect(router.state.location.search).toEqual({ q: 'Hund am Strand' })
    await tile('c')
    expect(shownIds()).toEqual(['a', 'b', 'c'])
    expect(screen.getByText(m.timeline_count({ count: 3, shown: '3' }))).toBeTruthy()
    expect(searches(calls)).toEqual([
      { text: 'Hund am Strand', scope: 'all', favourites: false, archived: false, offset: 0, limit: 100 },
    ])
  })

  it('is reached with Ctrl+K, and Escape clears the field before it leaves it', async () => {
    searchApi()
    const { user } = renderApp('/search?q=%22Strand%22')
    await tile('a')
    expect((field() as HTMLInputElement).value).toBe('Strand')

    document.body.focus()
    await user.keyboard('{Control>}k{/Control}')
    expect(document.activeElement).toBe(field())
    await user.keyboard('{Escape}')
    expect((field() as HTMLInputElement).value).toBe('')
    expect(document.activeElement).toBe(field())
    await user.keyboard('{Escape}')
    expect(document.activeElement).not.toBe(field())
  })

  it('does not search for nothing, and invites a description instead', async () => {
    const calls = searchApi()
    const { router, user } = renderApp('/search')

    expect(await screen.findByText(m.search_start_title())).toBeTruthy()
    await user.type(field(), '   {Enter}')
    expect(router.state.location.search).toEqual({})
    expect(searches(calls)).toEqual([])
  })

  it('says what a photo was found by, with the words that were found', async () => {
    const answer: SearchResults = {
      assets: found,
      total: 3,
      texts: [
        {
          assetId: 'a',
          rows: [
            {
              source: 'photo',
              parts: [
                { text: 'Summe ', found: false },
                { text: '12,99', found: true },
                { text: ' EUR', found: false },
              ],
            },
            { source: 'photo', parts: [{ text: '12,99', found: true }] },
          ],
        },
        {
          assetId: 'b',
          rows: [
            { source: 'fileName', parts: [{ text: '12,99.jpg', found: true }] },
            { source: 'camera', parts: [{ text: 'X-T5', found: false }] },
          ],
          keyword: [
            { text: 'Kasse ', found: false },
            { text: '12,99', found: true },
          ],
        },
      ],
      pictures: 'searched',
    }
    searchApi({}, () => json(200, answer))
    renderApp('/search?q=%2212%2C99%22')

    const first = await tile('a')
    expect(first.getAttribute('aria-label')).toContain(m.search_found_text({ text: 'Summe 12,99 EUR · 12,99' }))
    expect(first.textContent).toBe(m.search_found_text({ text: 'Summe 12,99 EUR · 12,99' }))
    expect([...first.querySelectorAll('mark')].map((mark) => mark.textContent)).toEqual(['12,99', '12,99'])
    const all = [
      m.search_found_file_name({ text: '12,99.jpg' }),
      m.search_found_camera({ text: 'X-T5' }),
      m.search_found_keyword({ text: 'Kasse 12,99' }),
    ]
    expect((await tile('b')).textContent).toBe(all.join(' · '))
    expect((await tile('c')).querySelector('mark')).toBeNull()
  })

  it.each<[PictureSearch, string]>([
    ['disabled', m.search_only_text_disabled()],
    ['notReady', m.search_only_text_not_ready()],
    ['unavailable', m.search_only_text_unavailable()],
  ])('says that only text was searched while pictures are %s', async (pictures, note) => {
    searchApi({}, () => json(200, { assets: found, total: 3, texts: [], pictures }))
    renderApp('/search?q=%22cake%22')
    expect(await screen.findByText(note)).toBeTruthy()
    expect(shownIds()).toEqual(['a', 'b', 'c'])
  })

  it('narrows a search with filters shown and cleared each on its own', async () => {
    const calls = searchApi()
    const { router, user } = renderApp('/search?q=%22cake%22')
    await tile('a')

    await user.click(screen.getByRole('button', { name: m.search_favourites() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', favourites: true }))
    await user.click(screen.getByRole('button', { name: m.search_kind_video() }))
    // A place is found by its names in the other language too.
    await user.type(screen.getByRole('combobox', { name: m.search_place() }), 'schweiz')
    await user.click(await screen.findByRole('option', { name: formatPlace(basel.place) }))

    await waitFor(() =>
      expect(router.state.location.search).toEqual({
        q: 'cake',
        favourites: true,
        kind: 'video',
        place: basel.place.id,
      }),
    )
    await waitFor(() =>
      expect(searches(calls).at(-1)).toEqual({
        text: 'cake',
        scope: 'all',
        kind: 'video',
        favourites: true,
        archived: false,
        place: basel.place.id,
        offset: 0,
        limit: 100,
      }),
    )
    expect(screen.getByRole('button', { name: m.search_kind_video() }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.getByRole<HTMLInputElement>('combobox', { name: m.search_place() }).value).toBe(
      formatPlace(basel.place),
    )

    // Pressing the chosen kind again shows photos and videos both.
    await user.click(screen.getByRole('button', { name: m.search_kind_video() }))
    await waitFor(() =>
      expect(router.state.location.search).toEqual({ q: 'cake', favourites: true, place: basel.place.id }),
    )
    await user.click(screen.getByRole('button', { name: m.search_clear_filters() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake' }))
    expect(screen.getByRole('button', { name: m.search_favourites() }).getAttribute('aria-pressed')).toBe('false')
    expect(screen.queryByRole('button', { name: m.search_clear_filters() })).toBeNull()
  })

  it('offers to clear the filters where nothing passes them, and only there', async () => {
    searchApi({}, ({ body }) => results(isSearch(body) && body.archived ? [] : found))
    const { router, user } = renderApp('/search?q=%22cake%22&archived=true')
    const nothing = async () => {
      const page = (await screen.findByText(m.search_empty_title())).closest<HTMLElement>('[data-slot="empty"]')
      return within(page ?? document.body)
    }

    await user.click((await nothing()).getByRole('button', { name: m.search_clear_filters() }))
    await tile('a')
    expect(router.state.location.search).toEqual({ q: 'cake' })

    // Without a text nothing is left to search for.
    await act(() => router.navigate({ to: '/search', search: { archived: true, kind: 'video' } }))
    await user.click((await nothing()).getByRole('button', { name: m.search_clear_filters() }))
    expect(await screen.findByText(m.search_start_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({})
  })

  it('has no filters to clear where the text alone finds nothing', async () => {
    searchApi({}, () => results([]))
    renderApp('/search?q=%22cake%22')
    await screen.findByText(m.search_empty_title())
    expect(screen.queryByRole('button', { name: m.search_clear_filters() })).toBeNull()
  })

  it('narrows a search to a collection and back', async () => {
    const calls = searchApi()
    const { router, user } = renderApp('/search?q=%22cake%22')
    await tile('a')

    const collection = () => screen.getByRole('combobox', { name: m.collection() })
    expect(collection().textContent).toContain(m.collection_any())
    await user.click(collection())
    await user.click(await screen.findByRole('option', { name: m.collection_screenshots() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', collection: 'screenshots' }))
    await waitFor(() => expect(searches(calls).at(-1)).toMatchObject({ text: 'cake', collection: 'screenshots' }))
    expect(collection().textContent).toContain(m.collection_screenshots())

    await user.click(collection())
    await user.click(await screen.findByRole('option', { name: m.collection_any() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake' }))
  })

  it('narrows a search to photos of several people at once, of one library', async () => {
    const [anna, ben, ours] = [person(1, 'Anna'), person(2, 'Ben'), person(3, 'Anna', { libraryId: shared.id })]
    const calls = searchApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/people?scope=all': () => json(200, peopleList([anna, ben, ours, person(4, null)])),
      'GET /api/people?scope=shared': () => json(200, peopleList([ours])),
      'GET /api/places?scope=shared': () => json(200, []),
    })
    const { router, user } = renderApp('/search?q=%22cake%22')
    await tile('a')

    const people = await screen.findByRole('combobox', { name: m.search_people() })
    await user.click(people)
    const options = async () => (await screen.findAllByRole('option')).map((option) => option.textContent)
    expect(await options()).toEqual(['Anna', 'Ben', `Anna${m.scope_shared()}`])
    await user.click(await screen.findByRole('option', { name: 'Anna' }))
    await waitFor(async () => expect(await options()).toEqual(['Anna', 'Ben']))
    await user.click(await screen.findByRole('option', { name: 'Ben' }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', people: [anna.id, ben.id] }))
    await waitFor(() => expect(searches(calls).at(-1)?.people).toEqual([anna.id, ben.id]))
    await user.keyboard('{Escape}')

    await user.click(await screen.findByRole('button', { name: m.search_remove_filter({ filter: 'Anna' }) }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', people: [ben.id] }))
    // The people of one library are not those of the other.
    await user.click(screen.getByRole('button', { name: m.scope_shared() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', scope: 'shared' }))
  })

  it('needs no words beside a filter, but says what to do once the last one is gone', async () => {
    const calls = searchApi()
    const { router, user } = renderApp('/search?favourites=true')
    await tile('a')
    expect(searches(calls)).toEqual([
      { text: '', scope: 'all', favourites: true, archived: false, offset: 0, limit: 100 },
    ])

    await user.click(screen.getByRole('button', { name: m.search_favourites() }))
    expect(await screen.findByText(m.search_start_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({})
    expect(searches(calls)).toHaveLength(1)
  })

  it('takes the words out of a search and keeps its filters', async () => {
    const calls = searchApi()
    const { router, user } = renderApp('/search?q=%22cake%22&rating=4')
    await tile('a')
    await user.clear(field())
    await user.type(field(), '{Enter}')
    await waitFor(() => expect(router.state.location.search).toEqual({ rating: 4 }))
    await waitFor(() => expect(searches(calls).at(-1)).toMatchObject({ text: '', rating: 4 }))
  })

  it('narrows a search to stars, or to photos without any', async () => {
    const calls = searchApi({ 'GET /api/keywords?scope=all': () => json(200, []) })
    const { router, user } = renderApp('/search?q=%22cake%22')
    await tile('a')

    await user.click(screen.getByRole('button', { name: m.search_more_filters() }))
    const stars = await screen.findByRole('group', { name: m.smart_rating() })
    await user.click(within(stars).getByRole('button', { name: m.rating_stars({ count: 4 }) }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', rating: 4 }))
    await waitFor(() => expect(searches(calls).at(-1)).toMatchObject({ rating: 4 }))

    await user.click(screen.getByRole('button', { name: m.rating_none() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake', unrated: true }))
    await waitFor(() => expect(searches(calls).at(-1)).toMatchObject({ unrated: true }))
    expect(searches(calls).at(-1)?.rating).toBeUndefined()
    await user.keyboard('{Escape}')

    await user.click(await screen.findByRole('button', { name: m.search_remove_filter({ filter: m.rating_none() }) }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake' }))
  })

  it('narrows a search to all of several keywords or to any, and says which', async () => {
    const calls = searchApi({
      'GET /api/keywords?scope=all': () =>
        json(200, [
          { name: 'Strand', assetCount: 9 },
          { name: 'Zoo', assetCount: 2 },
        ]),
    })
    const { router, user } = renderApp('/search?keywords=%5B%22Zoo%22%5D')
    await tile('a')
    await user.click(screen.getByRole('button', { name: m.search_more_filters() }))
    const input = await screen.findByRole('combobox', { name: m.keywords() })
    expect(screen.queryByRole('group', { name: m.keywords_match() })).toBeNull()
    await user.click(input)
    await user.click(await screen.findByRole('option', { name: 'Strand' }))

    const both = m.search_remove_filter({ filter: formatList(['Zoo', 'Strand']) })
    const either = m.search_remove_filter({ filter: formatChoice(['Zoo', 'Strand']) })
    await waitFor(() => expect(searches(calls).at(-1)).toMatchObject({ keywords: ['Zoo', 'Strand'] }))
    expect(searches(calls).at(-1)?.keywordsMatch).toBeUndefined()
    await user.keyboard('{Escape}')
    const match = await screen.findByRole('group', { name: m.keywords_match() })
    const [all, any] = [m.keywords_all(), m.keywords_any()].map((name) => within(match).getByRole('button', { name }))
    expect([all, any].map((choice) => choice?.getAttribute('aria-pressed'))).toEqual(['true', 'false'])
    if (any) await user.click(any)
    await waitFor(() => expect(searches(calls).at(-1)).toMatchObject({ keywordsMatch: 'any' }))
    expect(screen.queryByRole('button', { name: both, hidden: true })).toBeNull()

    await user.keyboard('{Escape}')
    await user.click(await screen.findByRole('button', { name: either }))
    await waitFor(() => expect(router.state.location.search).toEqual({}))
  })

  it('sets and removes when the assets were taken', async () => {
    searchApi()
    const { router, user } = renderApp('/search?q=%22cake%22&from=%222024-01-05%22')
    await tile('a')

    const from = m.search_dates_from({ from: formatDay('2024-01-05') })
    expect(screen.getByRole('button', { name: from })).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.search_remove_filter({ filter: from }) }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'cake' }))
    expect(screen.getByRole('button', { name: m.search_dates() })).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.search_remove_filter({ filter: from }) })).toBeNull()
  })

  it('takes a date range and the archive from the address, and drops what it cannot use', async () => {
    const calls = searchApi()
    renderApp('/search?q=%22snow%22&archived=true&from=%222024-01-05%22&to=%222024-02-29%22&kind=%22gif%22&place=-1')
    await tile('a')

    expect(searches(calls)).toEqual([
      {
        text: 'snow',
        scope: 'all',
        favourites: false,
        archived: true,
        from: '2024-01-05',
        to: '2024-02-29',
        offset: 0,
        limit: 100,
      },
    ])
    const range = m.search_dates_range({ from: formatDay('2024-01-05'), to: formatDay('2024-02-29') })
    expect(screen.getByRole('button', { name: m.search_remove_filter({ filter: range }) })).toBeTruthy()
    expect(screen.getByRole('button', { name: m.search_archived() }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.getByRole('button', { name: m.search_kind_image() }).getAttribute('aria-pressed')).toBe('false')
  })

  it('offers both libraries only to members of the shared one, and drops a place when the library changes', async () => {
    const calls = searchApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/people?scope=shared': () => json(200, peopleList([])),
      'GET /api/places?scope=shared': () => json(200, []),
    })
    const { router, user } = renderApp(`/search?q=%22dog%22&place=${basel.place.id}`)
    await tile('a')

    await user.click(await screen.findByRole('button', { name: m.scope_shared() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'dog', scope: 'shared' }))
    await waitFor(() => expect(searches(calls).at(-1)?.scope).toBe('shared'))
    await user.click(screen.getByRole('button', { name: m.search_clear_filters() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ q: 'dog' }))
    expect(screen.getByRole('button', { name: m.scope_shared() }).getAttribute('aria-pressed')).toBe('false')
  })

  it('opens a result in a viewer that steps through the results in their order', async () => {
    searchApi()
    const { router, user } = renderApp('/search?q=%22sunset%22')

    await user.click(await tile('a'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/search/a'))
    expect(router.state.location.search).toEqual({ q: 'sunset' })
    await screen.findByRole('dialog')
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/search/b'))
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/search/c'))
    expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/search'))
    expect(router.state.location.search).toEqual({ q: 'sunset' })
  })

  it('asks for the next page from the results it has, until it has them all', async () => {
    // The server may answer fewer than asked for; the next page starts after those.
    const page = (offset: number) =>
      Array.from({ length: offset === 0 ? 4 : 2 }, (_, index) => entry(`p${offset + index}`, '2024-01', 1))
    const calls = searchApi({}, (call) => {
      const offset = isSearch(call.body) ? (call.body.offset ?? 0) : 0
      return json(200, { assets: page(offset), total: 6 })
    })
    renderApp('/search?q=%22tree%22')

    await tile('p5')
    expect(searches(calls).map((body) => body.offset)).toEqual([0, 4])
  })

  it('says when nothing matches', async () => {
    searchApi({}, () => results([]))
    renderApp('/search?q=%22unicorn%22')

    expect(await screen.findByText(m.search_empty_title())).toBeTruthy()
  })

  it('says how far reading is when nothing is found yet, and looks again until all is read', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    let progress: SearchProgress = { pictures: { read: 1200, total: 5000 }, texts: { read: 7, total: 4000 } }
    let matches: TimelineAsset[] = []
    const calls = searchApi({ 'GET /api/search/progress?scope=all': () => json(200, progress) }, () => results(matches))
    renderApp('/search?q=%22unicorn%22')

    expect(await screen.findByText(m.search_unread_title())).toBeTruthy()
    const note = [
      m.search_unread(),
      m.search_unread_pictures({ read: '1,200', total: '5,000' }),
      m.search_unread_texts({ read: '7', total: '4,000' }),
    ]
    expect(screen.getByText(note.join(' '))).toBeTruthy()

    progress = {}
    matches = found
    await act(() => vi.advanceTimersByTimeAsync(40_000))
    await tile('a')
    expect(screen.queryByText(m.search_unread(), { exact: false })).toBeNull()
    const asked = calls.length
    await act(() => vi.advanceTimersByTimeAsync(120_000))
    expect(calls.length).toBe(asked)
  })

  it('says beside results what they may lack, unless only a few photos are still to be read', async () => {
    let progress: SearchProgress = { pictures: { read: 990, total: 1000 }, texts: { read: 989, total: 1000 } }
    searchApi({ 'GET /api/search/progress?scope=all': () => json(200, progress) })
    renderApp('/search?q=%22cake%22')
    const texts = m.search_unread_texts({ read: '989', total: '1,000' })
    expect(await screen.findByText(`${m.search_unread()} ${texts}`)).toBeTruthy()
    cleanup()

    progress = { texts: { read: 990, total: 1000 } }
    renderApp('/search?q=%22cake%22')
    await tile('a')
    expect(screen.queryByText(m.search_unread(), { exact: false })).toBeNull()
  })

  it.each([
    ['search_disabled', m.search_disabled_description],
    ['search_not_ready', m.search_not_ready_description],
  ])('says with %s that texts are still being read, too', async (code, description) => {
    const progress = { pictures: { read: 0, total: 5 }, texts: { read: 1, total: 5 } }
    searchApi({ 'GET /api/search/progress?scope=all': () => json(200, progress) }, () => apiError(409, code))
    renderApp('/search?q=%22dog%22')
    const note = `${description()} ${m.search_unread()} ${m.search_unread_texts({ read: '1', total: '5' })}`
    expect(await screen.findByText(note)).toBeTruthy()
  })

  it('says when smart search is off, and leads an admin to its settings', async () => {
    searchApi({ 'GET /api/me': () => json(200, { ...me, isAdmin: true }) }, () => apiError(409, 'search_disabled'))
    renderApp('/search?q=%22dog%22')

    expect(await screen.findByText(m.search_disabled_title())).toBeTruthy()
    expect(screen.getByRole('button', { name: m.search_open_settings() }).getAttribute('href')).toBe(
      '/admin/smart-search',
    )
  })

  it('says when smart search is off without a way to change it for members', async () => {
    searchApi({}, () => apiError(409, 'search_disabled'))
    renderApp('/search?q=%22dog%22')

    expect(await screen.findByText(m.search_disabled_title())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.search_open_settings() })).toBeNull()
  })

  it('says when the model is not ready yet, and searches again on request', async () => {
    let ready = false
    searchApi({}, () => (ready ? results() : apiError(409, 'search_not_ready')))
    const { user } = renderApp('/search?q=%22dog%22')

    expect(await screen.findByText(m.search_not_ready_title())).toBeTruthy()
    ready = true
    await user.click(screen.getByRole('button', { name: m.error_retry() }))
    await tile('a')
  })

  it('says when the model cannot run', async () => {
    searchApi({}, () => apiError(503, 'search_unavailable'))
    renderApp('/search?q=%22dog%22')

    expect(await screen.findByText(m.error_search_unavailable())).toBeTruthy()
  })
})
