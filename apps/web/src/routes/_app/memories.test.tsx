import { act, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Memory, TimelineAsset } from '@/lib/api/schema.gen'
import { formatDay } from '@/lib/format'
import { yearsAgo } from '@/lib/memories'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { faceId, person } from '@/test/people'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const DAY = '2026-12-23'
const taken = (id: string) => entry(id, '2023-12', 23)
const three = [taken('a'), taken('b'), taken('c')]

const memoryWith = (assets: readonly TimelineAsset[]): Memory => ({
  year: 2023,
  count: assets.length,
  firstDay: '2023-12-23',
  lastDay: '2023-12-23',
  cover: assets.slice(0, 3),
})

type Handlers = Parameters<typeof mockApi>[0]

/** The server with one memory, of what `assets` holds when it is asked. */
const memoryApi = (assets: () => readonly TimelineAsset[], overrides: Handlers = {}) =>
  mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    ...shellApi(),
    'GET /api/timeline/buckets': () => json(200, [bucket('2024-06', 1)]),
    'GET /api/timeline': () => json(200, [entry('t', '2024-06')]),
    'GET /api/memories': () => json(200, assets().length > 0 ? [memoryWith(assets())] : []),
    'GET /api/memories/2023': (call) => {
      const query = new URL(call.path, 'http://test').searchParams
      const [offset, limit] = [Number(query.get('offset')), Number(query.get('limit'))]
      return json(200, { assets: assets().slice(offset, offset + limit), hasMore: assets().length > offset + limit })
    },
    ...Object.fromEntries(assets().map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    ...overrides,
  })

const pagesOf = (calls: ApiCall[]) =>
  calls.flatMap(({ path }) => (path.startsWith('/api/memories/2023?') ? [path.split('?')[1]] : []))
const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
const tileShown = (id: string) => waitFor(() => tile(id) ?? Promise.reject())
const shownIds = () =>
  [...document.querySelectorAll('[data-asset-id]')].map((element) => element.getAttribute('data-asset-id'))
const enabled = (name: string) =>
  waitFor(() => expect(screen.getByRole('button', { name }).hasAttribute('disabled')).toBe(false))

describe('a memory', () => {
  it('opens from the timeline, steps through its photos in the viewer and leads back the way one came', async () => {
    const calls = memoryApi(() => three)
    const { router, user } = renderApp('/?scope=shared')

    const strip = await screen.findByRole('region', { name: m.nav_memories() })
    await user.click(within(strip).getByRole('link'))
    await waitFor(() => expect(router.state.location.pathname).toMatch(/^\/memories\/\d{4}-\d\d-\d\d\/2023$/))
    const address = router.state.location.pathname
    expect(router.state.location.search).toEqual({ scope: 'shared' })

    await tileShown('a')
    window.scrollTo(0, 1)
    await user.click(await tileShown('a'))
    await waitFor(() => expect(router.state.location.pathname).toBe(`${address}/a`))
    expect(shownIds()).toEqual(['a', 'b', 'c'])
    await screen.findByRole('dialog')
    expect(window.scrollY).toBe(1)
    await enabled(m.viewer_next())
    await user.keyboard('{ArrowRight}{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`${address}/c`))
    expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(address))
    await waitFor(() => expect(document.activeElement).toBe(tile('c')))

    act(() => router.history.back())
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    expect(new Set(pagesOf(calls))).toEqual(new Set([`scope=shared&date=${address.split('/')[2]}&offset=0&limit=200`]))
  })

  it('names the people of its photos in the viewer', async () => {
    const anna = person(1, 'Anna')
    const faces = [
      { id: faceId(1), left: 0.1, top: 0.1, width: 0.1, height: 0.1, person: anna, suggestion: null },
      { id: faceId(2), left: 0.4, top: 0.1, width: 0.1, height: 0.1, person: null, suggestion: null },
    ]
    memoryApi(() => three, {
      'GET /api/assets/a': () => json(200, detail(taken('a'), { faces })),
      'GET /api/people?scope=all': () => json(200, { enabled: true, people: [anna], suggestionCount: 0 }),
    })
    const { user } = renderApp(`/memories/${DAY}/2023/a`)

    await screen.findByRole('dialog')
    await user.keyboard('i')
    const info = within(await screen.findByRole('complementary', { name: m.viewer_info() }))
    expect((await info.findByRole('link', { name: 'Anna' })).getAttribute('href')).toBe(`/people/${anna.id}`)
    expect(info.getByRole('button', { name: m.person_add_name() })).toBeTruthy()
  })

  it('says how long ago it was, when, and how much it holds, and leads to the photos', async () => {
    memoryApi(() => three)
    const { router, user } = renderApp(`/memories/${DAY}/2023?scope=personal`)

    expect(await screen.findByRole('heading', { level: 2, name: yearsAgo(DAY, 2023) })).toBeTruthy()
    expect(
      await screen.findByText(`${formatDay('2023-12-23')} · ${m.timeline_count({ count: 3, shown: '3' })}`),
    ).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.memory_back() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(router.state.location.search).toEqual({ scope: 'personal' })
  })

  it('asks for the photos of a large day in pages', async () => {
    const many = Array.from({ length: 203 }, (_, index) => taken(`p${index}`))
    const calls = memoryApi(() => many)
    // Tall enough for the end of the first page to come into view.
    vi.stubGlobal('innerHeight', 100_000)
    renderApp(`/memories/${DAY}/2023`)

    await tileShown('p202')
    expect(pagesOf(calls)).toEqual([0, 200].map((offset) => `scope=all&date=${DAY}&offset=${offset}&limit=200`))
  })

  it('steps on from an address further down than the first page', async () => {
    const many = Array.from({ length: 402 }, (_, index) => taken(`p${index}`))
    memoryApi(() => many)
    const { router, user } = renderApp(`/memories/${DAY}/2023/p400`)

    await screen.findByRole('dialog')
    await enabled(m.viewer_previous())
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/memories/${DAY}/2023/p399`))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/memories/${DAY}/2023`))
  })

  it('picks photos and trashes them like the timeline, and says when nothing is left', async () => {
    let left: readonly TimelineAsset[] = three
    const calls = memoryApi(() => left, {
      'POST /api/commands': (call) => {
        left = []
        return applied(call)
      },
    })
    const { user } = renderApp(`/memories/${DAY}/2023`)

    ;(await tileShown('a')).focus()
    await user.keyboard(' {ArrowRight}{ArrowRight}{Shift>} {/Shift}')
    const bar = await screen.findByRole('toolbar')
    await user.click(within(bar).getByRole('button', { name: m.action_trash() }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))

    expect(await screen.findByText(m.memory_empty_title())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['a', 'b', 'c'] }])
  })

  it('shows what another client adds', async () => {
    let assets: readonly TimelineAsset[] = three.slice(1)
    memoryApi(() => assets)
    renderApp(`/memories/${DAY}/2023`)
    await tileShown('b')

    act(() => FakeEventSource.opened.at(-1)?.change(1))
    assets = three
    act(() => FakeEventSource.opened.at(-1)?.change(2))
    await tileShown('a')
    expect(shownIds()).toEqual(['a', 'b', 'c'])
  })

  it('offers to try again when it cannot be loaded', async () => {
    let fail = true
    memoryApi(() => three, {
      'GET /api/memories/2023': () =>
        fail ? apiError(400, 'invalid_request') : json(200, { assets: three, hasMore: false }),
    })
    const { user } = renderApp(`/memories/${DAY}/2023`)

    expect(await screen.findByText(m.error_invalid_request())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))
    await tileShown('a')
  })

  it.each(['2026-02-30/2023', '2026-12-23/2026', '2026-12-23/long-ago', '2026-12-23/2026/a'])(
    'asks for nothing at an address that names none: %s',
    async (address) => {
      const calls = memoryApi(() => [])
      renderApp(`/memories/${address}`)

      expect(await screen.findByText(m.memory_not_found_title())).toBeTruthy()
      expect(screen.queryByRole('dialog')).toBeNull()
      expect(calls.filter(({ path }) => path.startsWith('/api/memories'))).toEqual([])
    },
  )
})
