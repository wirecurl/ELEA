import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Pin, Trip } from '@/lib/api/schema.gen'
import { collectionName } from '@/lib/collections'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { chooseLibrary, me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'
import { tripOf } from '@/test/trips'

let restoreWidth: () => void

beforeEach(() => (restoreWidth = withLayoutWidth(1000)))

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
  localStorage.clear()
})

const idOf = (n: number) => `01890a5d-ac96-7abc-8def-${String(n).padStart(12, '0')}`
const nice = tripOf()
const named = tripOf({ id: idOf(2), name: 'Honeymoon', coverAssetId: 'b' })
const hidden = tripOf({ id: idOf(3), name: 'Work', hidden: true })
const here = [entry('a', '2024-05', 17), entry('b', '2024-05', 15)]

function tripsApi(trips: () => readonly Trip[], overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/collections': () => json(200, []),
    'GET /api/collections/progress': () => {
      const complete = { state: 'complete', photos: { read: 2, total: 2 } }
      return json(200, { contents: complete, qrCodes: complete })
    },
    'GET /api/trips': () => json(200, trips()),
    [`GET /api/timeline/buckets?scope=all&trip=${nice.id}`]: () => json(200, [bucket('2024-05', 2)]),
    [`GET /api/timeline?scope=all&trip=${nice.id}&month=2024-05&offset=0&limit=2000`]: () => json(200, here),
    'GET /api/assets/a': () => json(200, detail(here[0] ?? entry('a', '2024-05'))),
    'GET /api/assets/b': () => json(200, detail(here[1] ?? entry('b', '2024-05'))),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const links = (within: HTMLElement) =>
  [...within.querySelectorAll('li a')].map((link) => link.getAttribute('href')?.split('/').at(-1))
const section = () => screen.findByRole('region', { name: m.trips() })

describe('trips', () => {
  it('show the latest among the collections, and lead to all', async () => {
    const many = Array.from({ length: 8 }, (_, n) => tripOf({ id: idOf(n + 10), hidden: n === 1 }))
    tripsApi(() => many)
    const { user, router } = renderApp('/collections')

    const latest = await section()
    expect(links(latest)).toEqual([10, 12, 13, 14, 15, 16].map(idOf))
    expect(within(latest).getAllByText('Nice')).toHaveLength(6)
    await user.click(within(latest).getByRole('link', { name: m.trips() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/collections/trips'))
    await waitFor(() => expect(document.querySelectorAll('li a[href^="/collections/trips/"]')).toHaveLength(7))
    expect(screen.getByRole('link', { name: m.nav_collections() }).getAttribute('data-status')).toBe('active')
  })

  it('leave no trace among the collections while there are none, or while they cannot be loaded', async () => {
    tripsApi(() => [], { 'GET /api/trips': () => apiError(500, 'internal') })
    renderApp('/collections')

    expect(await screen.findByText(m.collections_empty_title())).toBeTruthy()
    expect(screen.queryByRole('region', { name: m.trips() })).toBeNull()
  })

  it('hold up neither the other collections nor what else is pinned', async () => {
    let answer: (response: Response) => void = () => {}
    const pins: Pin[] = [{ kind: 'trip', tripId: nice.id }, { kind: 'places' }]
    tripsApi(() => [], {
      'GET /api/collections': () =>
        json(200, [{ collection: 'screenshots', assetCount: 3, coverAssetId: 'c', coverThumbhash: null }]),
      'GET /api/places': () => json(200, []),
      'GET /api/pins': () => json(200, pins),
      'GET /api/trips': () => new Promise<Response>((resolve) => (answer = resolve)),
    })
    renderApp('/collections')
    const headings = () => screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent)

    expect(await screen.findByText(collectionName('screenshots'))).toBeTruthy()
    const before = headings()
    expect(before).toContain(m.trips())
    expect(within(await section()).getByRole('status', { name: m.ui_loading() })).toBeTruthy()
    const pinned = within(screen.getByRole('region', { name: m.collections_pinned() }))
    expect(pinned.getAllByRole('link').map((link) => link.textContent)).toEqual([
      m.trip() + m.ui_loading(),
      expect.stringContaining(m.nav_places()),
    ])
    answer(json(200, [nice]))

    expect(await within(await section()).findByText('Nice')).toBeTruthy()
    expect(within(await section()).queryByRole('status')).toBeNull()
    expect(pinned.getByText('Nice')).toBeTruthy()
    expect(headings()).toEqual(before)
  })

  it('can still be reached when all are hidden', async () => {
    tripsApi(() => [hidden])
    const { user } = renderApp('/collections')

    const all = within(await section())
    expect(all.getByText(m.trips_all_hidden())).toBeTruthy()
    await user.click(all.getByRole('link', { name: m.trips() }))
    expect(await screen.findByRole('heading', { level: 2, name: m.trips() })).toBeTruthy()
    await user.click(await screen.findByRole('button', { name: m.trips_show_hidden() }))

    expect(links(await screen.findByRole('region', { name: m.trips_hidden() }))).toEqual([hidden.id])
    expect(screen.queryByText(m.trips_all_hidden())).toBeNull()
  })

  it('explain themselves while there are none', async () => {
    tripsApi(() => [])
    renderApp('/collections/trips')

    expect(await screen.findByText(m.trips_empty_title())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.trips_show_hidden() })).toBeNull()
  })

  it('offer to try again when they cannot be loaded', async () => {
    let fails = true
    tripsApi(() => [nice], { 'GET /api/trips': () => (fails ? apiError(500, 'internal') : json(200, [nice])) })
    const { user } = renderApp('/collections/trips')

    const again = await screen.findByRole('button', { name: m.error_retry() })
    fails = false
    await user.click(again)

    expect(await screen.findByText('Nice')).toBeTruthy()
  })

  it('get a name, lose it, and go out of sight and back', async () => {
    let trips = [nice, named]
    const calls = tripsApi(() => trips)
    const { user } = renderApp('/collections/trips')
    const choose = async (name: string, item: string) => {
      await user.click(await screen.findByRole('button', { name: m.card_actions({ name }) }))
      await user.click(await screen.findByRole('menuitem', { name: item }))
    }

    await choose('Nice', m.trip_add_name())
    const name = within(await screen.findByRole('dialog', { name: m.trip_name_title() })).getByRole('textbox')
    trips = [{ ...nice, name: 'By the sea' }, named]
    await user.type(name, 'By the sea{Enter}')
    await choose('Honeymoon', m.trip_remove_name())
    expect(await screen.findByText(m.trip_name_removed())).toBeTruthy()
    trips = [{ ...nice, name: 'By the sea', hidden: true }, named]
    await choose('By the sea', m.trip_hide())
    expect(await screen.findByText(m.trip_hidden())).toBeTruthy()
    await waitFor(() => expect(screen.queryByText('By the sea')).toBeNull())
    await user.click(await screen.findByRole('button', { name: m.trips_show_hidden() }))
    await user.click(await screen.findByRole('button', { name: m.card_actions({ name: 'By the sea' }) }))
    expect(await screen.findByRole('menuitem', { name: m.trip_show() })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: m.pin_add() })).toBeNull()
    trips = [nice]
    await user.click(screen.getByRole('menuitem', { name: m.trip_show() }))
    expect(await screen.findByText(m.trip_shown())).toBeTruthy()

    expect(commandsIn(calls)).toEqual([
      { type: 'renameTrip', tripId: nice.id, name: 'By the sea' },
      { type: 'renameTrip', tripId: named.id, name: null },
      { type: 'setTripHidden', tripId: nice.id, hidden: true },
      { type: 'setTripHidden', tripId: nice.id, hidden: false },
    ])
  })

  it('say why a name was refused, and keep it to try again', async () => {
    tripsApi(() => [nice], { 'POST /api/commands': () => apiError(404, 'trip_not_found') })
    const { user } = renderApp('/collections/trips')

    await user.click(await screen.findByRole('button', { name: m.card_actions({ name: 'Nice' }) }))
    await user.click(await screen.findByRole('menuitem', { name: m.trip_add_name() }))
    const dialog = await screen.findByRole('dialog', { name: m.trip_name_title() })
    await user.type(within(dialog).getByRole('textbox'), 'Sea{Enter}')

    expect(await screen.findByText(m.error_trip_not_found())).toBeTruthy()
    expect(within(dialog).getByRole<HTMLInputElement>('textbox').value).toBe('Sea')
  })

  it('open in the timeline grid with their days, and their photos in a viewer over it', async () => {
    tripsApi(() => [nice])
    const { user, router } = renderApp(`/collections/trips/${nice.id}`)

    expect(await screen.findByRole('heading', { level: 2, name: 'Nice' })).toBeTruthy()
    const days = (await screen.findByText(/2024 · /)).textContent.replaceAll(/\s/g, ' ')
    expect(days).toBe(`May 15 – 17, 2024 · ${m.timeline_count({ count: 2, shown: '2' })}`)
    await waitFor(() => expect(document.querySelectorAll('[data-asset-id]')).toHaveLength(2))
    const tile = document.querySelector<HTMLElement>('[data-asset-id="b"]')
    if (!tile) throw new Error('no tile')
    await user.click(tile)
    await waitFor(() => expect(router.state.location.pathname).toBe(`/collections/trips/${nice.id}/b`))
    expect(await screen.findByRole('dialog')).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/collections/trips/${nice.id}`))
  })

  it.each([idOf(99), 'nowhere'])('say so when the address leads to none: %s', async (id) => {
    tripsApi(() => [nice], { [`GET /api/timeline/buckets?scope=all&trip=${idOf(99)}`]: () => json(200, []) })
    renderApp(`/collections/trips/${id}`)

    expect(await screen.findByText(m.trip_not_found_title())).toBeTruthy()
  })

  it('stay when one library holds nothing of them', async () => {
    tripsApi(() => [nice], {
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/trips?scope=shared': () => json(200, []),
      [`GET /api/timeline/buckets?scope=shared&trip=${nice.id}`]: () => json(200, []),
    })
    const { user } = renderApp(`/collections/trips/${nice.id}?scope=shared`)

    expect(await screen.findByText(m.trip_empty_title())).toBeTruthy()
    expect(screen.queryByText(m.trip_not_found_title())).toBeNull()
    await chooseLibrary(user, m.library_shared(), m.library_both())
    expect(await screen.findByRole('heading', { level: 2, name: 'Nice' })).toBeTruthy()
  })

  it('are pinned to the top, but not while they are hidden', async () => {
    const pins: Pin[] = [nice, hidden].map(({ id }) => ({ kind: 'trip', tripId: id }))
    const calls = tripsApi(() => [nice, hidden], { 'GET /api/pins': () => json(200, pins) })
    const { user } = renderApp('/collections')

    const pinned = await screen.findByRole('region', { name: m.collections_pinned() })
    expect(links(pinned)).toEqual([nice.id])
    await user.click(within(pinned).getByRole('button', { name: m.card_actions({ name: 'Nice' }) }))
    await user.click(await screen.findByRole('menuitem', { name: m.pin_remove() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'unpin', pin: pins[0] }]))
  })
})
