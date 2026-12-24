import { act, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { localDay } from '@/lib/album-links'
import type { Memory } from '@/lib/api/schema.gen'
import { formatDay } from '@/lib/format'
import { yearsAgo } from '@/lib/memories'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, json, mockApi } from '@/test/api'
import { chooseLibrary, libraryFilter, me, renderApp, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { bucket, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]

const memory = (year: number, count: number, cover: string[]): Memory => ({
  year,
  count,
  firstDay: `${year}-12-23`,
  lastDay: `${year}-12-23`,
  cover: cover.map((id) => entry(id, `${year}-12`, 23)),
})
const memories = [memory(2025, 1, ['m1']), memory(2023, 1234, ['m2', 'm3', 'm4'])]

type Handlers = Parameters<typeof mockApi>[0]

const timelineApi = (overrides: Handlers = {}) =>
  mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    ...shellApi(),
    'GET /api/timeline/buckets': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline': () => json(200, june),
    'GET /api/memories': () => json(200, memories),
    ...overrides,
  })

/** An answer the test gives when it is ready to. */
function pending() {
  let give: (response: Response) => void = () => undefined
  const answer = new Promise<Response>((resolve) => {
    give = resolve
  })
  return { get: () => answer, give: (response: Response) => give(response) }
}

const asked = (calls: ApiCall[]) =>
  calls.flatMap(({ path }) => (path.startsWith('/api/memories?') ? [path.slice('/api/memories?'.length)] : []))
const strip = () => screen.queryByRole('region', { name: m.nav_memories() })
const stripShown = () => screen.findByRole('region', { name: m.nav_memories() })
const cards = async () => within(await stripShown()).getAllByRole('link')
const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
const tileShown = (id: string) => waitFor(() => tile(id) ?? Promise.reject())

describe('memories above the timeline', () => {
  it('are asked for the day it is here and lead to each earlier year, the latest first', async () => {
    const calls = timelineApi()
    renderApp('/')

    const links = await cards()
    const today = localDay(new Date())
    expect(asked(calls)).toEqual([`scope=all&date=${today}`])
    expect(links.map((link) => link.getAttribute('href'))).toEqual([
      `/memories/${today}/2025`,
      `/memories/${today}/2023`,
    ])
    expect(links.map((link) => link.getAttribute('aria-label'))).toEqual([
      `${yearsAgo(today, 2025)}, ${formatDay('2025-12-23')}, ${m.timeline_count({ count: 1, shown: '1' })}`,
      `${yearsAgo(today, 2023)}, ${formatDay('2023-12-23')}, ${m.timeline_count({ count: 1234, shown: '1,234' })}`,
    ])
    expect(links.map((link) => link.querySelectorAll('img[loading="lazy"]').length)).toEqual([1, 3])
    await tileShown('a')
    expect(strip()?.compareDocumentPosition(await tileShown('a'))).toBe(Node.DOCUMENT_POSITION_FOLLOWING)
  })

  it('leave no strip when there are none', async () => {
    timelineApi({ 'GET /api/memories': () => json(200, []) })
    renderApp('/')

    await tileShown('a')
    expect(strip()).toBeNull()
  })

  it('leave the timeline alone when they cannot be loaded, without asking again', async () => {
    const calls = timelineApi({ 'GET /api/memories': () => apiError(500, 'internal') })
    renderApp('/')

    await tileShown('a')
    expect(strip()).toBeNull()
    expect(screen.queryByRole('alert')).toBeNull()
    expect(asked(calls)).toHaveLength(1)
  })

  it('arrive together with the timeline, so nothing moves down', async () => {
    const answer = pending()
    const calls = timelineApi({ 'GET /api/memories': answer.get })
    renderApp('/')

    await waitFor(() => expect(calls.some(({ path }) => path.startsWith('/api/timeline/buckets'))).toBe(true))
    await waitFor(() => expect(libraryFilter(m.library_both())).toBeTruthy())
    expect(tile('a')).toBeNull()
    expect(screen.getByRole('status', { name: m.ui_loading() })).toBeTruthy()

    act(() => answer.give(json(200, memories)))
    await tileShown('a')
    expect(strip()).toBeTruthy()
  })

  it('follow the library that is shown, and only the photos have them', async () => {
    const calls = timelineApi()
    const { router, user } = renderApp('/')
    await stripShown()
    await chooseLibrary(user, m.library_both(), m.library_shared())
    await waitFor(() => expect(router.state.location.search).toEqual({ scope: 'shared' }))
    const today = localDay(new Date())
    await waitFor(async () =>
      expect((await cards()).map((link) => link.getAttribute('href'))).toEqual([
        `/memories/${today}/2025?scope=shared`,
        `/memories/${today}/2023?scope=shared`,
      ]),
    )
    expect(asked(calls)).toEqual([`scope=all&date=${today}`, `scope=shared&date=${today}`])

    await act(() => router.navigate({ to: '/favourites' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/favourites'))
    await tileShown('a')
    expect(strip()).toBeNull()
    await act(() => router.navigate({ to: '/archive' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/archive'))
    await tileShown('a')
    expect(strip()).toBeNull()
    expect(asked(calls)).toHaveLength(2)
  })

  it('change with the day while the page stays open, the old ones staying until the new are there', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, now: new Date(2026, 11, 22, 23, 59, 30) })
    const next = pending()
    const calls = timelineApi({ 'GET /api/memories?scope=all&date=2026-12-23': next.get })
    renderApp('/')
    const hrefs = async () => (await cards()).map((link) => link.getAttribute('href'))
    expect(await hrefs()).toEqual(['/memories/2026-12-22/2025', '/memories/2026-12-22/2023'])
    const grid = await tileShown('a')

    await act(() => vi.advanceTimersByTimeAsync(30_000))
    await waitFor(() => expect(asked(calls)).toEqual(['scope=all&date=2026-12-22', 'scope=all&date=2026-12-23']))
    expect(await hrefs()).toEqual(['/memories/2026-12-22/2025', '/memories/2026-12-22/2023'])
    expect(tile('a')).toBe(grid)

    act(() => next.give(json(200, [memory(2020, 2, ['m5', 'm6'])])))
    await waitFor(async () => expect(await hrefs()).toEqual(['/memories/2026-12-23/2020']))
    expect(tile('a')).toBe(grid)
  })

  it('follow what other clients change, without taking the timeline away', async () => {
    let current = memories
    timelineApi({ 'GET /api/memories': () => json(200, current) })
    renderApp('/')
    expect(await cards()).toHaveLength(2)
    const grid = await tileShown('a')
    const change = (seq: number) => act(() => FakeEventSource.opened.at(-1)?.change(seq))

    change(1)
    current = memories.slice(1)
    change(2)
    await waitFor(async () => expect(await cards()).toHaveLength(1))
    current = []
    change(3)
    await waitFor(() => expect(strip()).toBeNull())
    current = memories
    change(4)
    expect(await cards()).toHaveLength(2)
    expect(tile('a')).toBe(grid)
  })
})
