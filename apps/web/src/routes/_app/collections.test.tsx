import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Collection, CollectionSummary } from '@/lib/api/schema.gen'
import { formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { baseLocale, setLocale } from '@/paraglide/runtime'
import { json, mockApi } from '@/test/api'
import { chooseLibrary, me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => (restoreWidth = withLayoutWidth(1000)))

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
  localStorage.clear()
  void setLocale(baseLocale, { reload: false })
})

const summary = (collection: Collection, assetCount: number, cover = 'a'): CollectionSummary => ({
  collection,
  assetCount,
  coverAssetId: cover,
  coverThumbhash: null,
})

const here = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]

function collectionsApi(overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/collections?scope=all': () =>
      json(200, [summary('recentlyAdded', 1), summary('takenByMe', 3), summary('selfies', 2, 'b')]),
    'GET /api/timeline/buckets?scope=all&collection=selfies': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&collection=selfies&month=2024-06&offset=0&limit=2000': () => json(200, here),
    'GET /api/assets/a': () => json(200, detail(here[0] ?? entry('a', '2024-06'))),
    'GET /api/assets/b': () => json(200, detail(here[1] ?? entry('b', '2024-06'))),
    ...overrides,
  })
}

const headings = () => screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent)
const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)

describe('collections', () => {
  it('shows those that hold something in groups, with their cover and count', async () => {
    collectionsApi()
    renderApp('/collections')

    const forYou = within(await screen.findByRole('region', { name: m.collections_for_you() }))
    expect(forYou.getAllByRole('link').map((link) => link.textContent)).toEqual([
      `${m.collection_recently_added()}${m.timeline_count({ count: 1, shown: '1' })}`,
      `${m.collection_taken_by_me()}${m.timeline_count({ count: 3, shown: '3' })}`,
    ])
    const types = within(screen.getByRole('region', { name: m.collections_media_types() }))
    const selfies = types.getByRole('link')
    expect(selfies.getAttribute('href')).toBe('/collections/selfies')
    expect(selfies.querySelector('img')?.getAttribute('src')).toBe('/api/assets/b/thumbnail')
    expect(headings()).toEqual([m.collections_for_you(), m.collections_media_types()])
  })

  it.each([
    ['takenByMe', m.collections_for_you],
    ['raw', m.collections_media_types],
  ] as const)('leaves out the heading of a group without any beside %s', async (collection, heading) => {
    collectionsApi({ 'GET /api/collections?scope=all': () => json(200, [summary(collection, 1)]) })
    renderApp('/collections')

    expect(await screen.findByRole('region', { name: heading() })).toBeTruthy()
    expect(headings()).toEqual([heading()])
  })

  it('explains itself while there is nothing', async () => {
    collectionsApi({ 'GET /api/collections?scope=all': () => json(200, []) })
    renderApp('/collections')

    expect(await screen.findByText(m.collections_empty_title())).toBeTruthy()
    expect(screen.getByText(m.collections_empty_description())).toBeTruthy()
  })

  it('offers to try again when they cannot be loaded', async () => {
    let fails = true
    collectionsApi({
      'GET /api/collections?scope=all': () =>
        fails ? json(400, { error: 'invalid_request', message: '' }) : json(200, [summary('raw', 1)]),
    })
    const { user } = renderApp('/collections')
    const again = await screen.findByRole('button', { name: m.error_retry() })
    fails = false
    await user.click(again)

    expect(await screen.findByText(m.collection_raw())).toBeTruthy()
  })

  it('opens one in the timeline grid, and its assets in a viewer over it', async () => {
    const calls = collectionsApi()
    const { router, user } = renderApp('/collections')

    await user.click(await screen.findByText(m.collection_selfies()))

    expect(await screen.findByRole('heading', { level: 2, name: m.collection_selfies() })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/collections/selfies')
    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
    expect(screen.getAllByText(m.timeline_count({ count: 2, shown: '2' })).length).toBeGreaterThan(0)
    await waitFor(() => expect(tile('b')).toBeTruthy())
    await user.click(tile('a') ?? document.body)
    await waitFor(() => expect(router.state.location.pathname).toBe('/collections/selfies/a'))
    await screen.findByRole('dialog')
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/collections/selfies/b'))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/collections/selfies'))
    expect(calls.map((call) => call.path)).not.toContain('/api/timeline/buckets?scope=all')

    await user.click(screen.getByRole('link', { name: m.collection_back() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/collections'))
  }, 10_000)

  it('keeps the library chosen from the list to the timeline of one', async () => {
    collectionsApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/collections?scope=shared': () => json(200, [summary('raw', 2)]),
      'GET /api/collections?scope=personal': () => json(200, []),
      'GET /api/timeline/buckets?scope=shared&collection=raw': () => json(200, []),
      'GET /api/timeline/buckets?scope=personal&collection=raw': () => json(200, []),
    })
    const { router, user } = renderApp('/collections?scope=shared')

    await user.click(await screen.findByText(m.collection_raw()))

    expect(await screen.findByText(m.collection_empty_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    await chooseLibrary(user, m.library_shared(), m.library_personal())
    await waitFor(() => expect(router.state.location.search).toEqual({ scope: 'personal' }))
    expect(router.state.location.pathname).toBe('/collections/raw')
  })

  it.each([
    ['recentlyAdded', m.timeline_added],
    ['recentlyEdited', m.timeline_edited],
  ] as const)('says what the months of %s go by', async (collection, title) => {
    collectionsApi({
      [`GET /api/timeline/buckets?scope=all&collection=${collection}`]: () => json(200, [bucket('2026-02', 2)]),
      [`GET /api/timeline?scope=all&collection=${collection}&month=2026-02&offset=0&limit=2000`]: () => json(200, here),
    })
    renderApp(`/collections/${collection}`)

    expect(
      await screen.findByRole('heading', { level: 2, name: title({ month: formatMonth('2026-02') }) }),
    ).toBeTruthy()
  })

  it('asks the server where a photo is among those edited last', async () => {
    collectionsApi({
      'GET /api/timeline/buckets?scope=all&collection=recentlyEdited': () => json(200, [bucket('2026-02', 2)]),
      'GET /api/timeline/positions/a?scope=all&collection=recentlyEdited': () =>
        json(200, { month: '2026-02', index: 0 }),
      'GET /api/timeline?scope=all&collection=recentlyEdited&month=2026-02&offset=0&limit=2000': () => json(200, here),
    })
    const { router, user } = renderApp('/collections/recentlyEdited/a')
    await screen.findByRole('dialog')

    await waitFor(async () => {
      await user.keyboard('{ArrowRight}')
      expect(router.state.location.pathname).toBe('/collections/recentlyEdited/b')
    })
  })

  it('says an address that names no collection leads nowhere', async () => {
    collectionsApi()
    for (const path of ['/collections/pets', '/collections/Selfies', '/collections/toString']) {
      renderApp(path)
      expect(await screen.findByText(m.collection_not_found_title())).toBeTruthy()
      cleanup()
    }
  })
})
