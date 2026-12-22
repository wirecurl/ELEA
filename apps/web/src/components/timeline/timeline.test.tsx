import { screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20, { favourite: true }), entry('b', '2024-06', 10), entry('c', '2024-06', 2)]
const may = [entry('d', '2024-05', 31, { kind: 'video', durationMs: 75_000 }), entry('e', '2024-05', 1, { raw: true })]

function timelineApi(overrides: Record<string, () => Response> = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/libraries/shared/invitations': () => json(200, []),
    'GET /api/timeline/buckets?scope=all': () =>
      json(200, [
        { month: '2024-06', count: 3 },
        { month: '2024-05', count: 2 },
      ]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, june),
    'GET /api/timeline?scope=all&month=2024-05': () => json(200, may),
    ...overrides,
  })
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)

describe('timeline', () => {
  it('heads each month with its count and shows its assets newest first', async () => {
    timelineApi()
    renderApp('/')

    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
    expect(screen.getByRole('heading', { level: 2, name: formatMonth('2024-05') })).toBeTruthy()
    expect(screen.getAllByText(m.timeline_count({ count: 3, shown: '3' })).length).toBeGreaterThan(0)
    await waitFor(() => expect(tile('e')).toBeTruthy())
    const ids = [...document.querySelectorAll('[data-asset-id]')].map((element) =>
      element.getAttribute('data-asset-id'),
    )
    expect(ids).toEqual(['a', 'b', 'c', 'd', 'e'])
    expect(tile('a')?.getAttribute('aria-label')).toContain(m.tile_favourite())
    expect(tile('d')?.getAttribute('aria-label')).toContain(m.tile_video())
    expect(tile('d')?.textContent).toContain('1:15')
    expect(tile('e')?.textContent).toContain(m.tile_raw())
    expect(screen.queryByRole('group', { name: m.scope_label() })).toBeNull()
  })

  it('switches between both libraries and one of them for a member of the shared library', async () => {
    const calls = timelineApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/timeline/buckets?scope=shared': () => json(200, []),
    })
    const { router, user } = renderApp('/')

    await user.click(await screen.findByRole('button', { name: m.scope_shared() }))

    expect(await screen.findByText(m.photos_empty_shared_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    expect(calls.map((call) => call.path)).toContain('/api/timeline/buckets?scope=shared')
    expect(screen.getByRole('button', { name: m.scope_shared() }).getAttribute('aria-pressed')).toBe('true')
  })

  it('says when a library has nothing yet', async () => {
    timelineApi({ 'GET /api/timeline/buckets?scope=all': () => json(200, []) })
    renderApp('/')

    expect(await screen.findByText(m.photos_empty_title())).toBeTruthy()
  })

  it('offers to try again when the months cannot be loaded', async () => {
    let fail = true
    timelineApi({
      'GET /api/timeline/buckets?scope=all': () =>
        fail ? apiError(400, 'invalid_request') : json(200, [{ month: '2024-06', count: 3 }]),
    })
    const { user } = renderApp('/')

    expect(await screen.findByText(m.error_invalid_request())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
  })

  it('offers to try again when a month cannot be loaded', async () => {
    let fail = true
    timelineApi({
      'GET /api/timeline?scope=all&month=2024-05': () => (fail ? apiError(400, 'invalid_request') : json(200, may)),
    })
    const { user } = renderApp('/')

    expect(await screen.findByText(m.timeline_month_error())).toBeTruthy()
    expect(tile('a')).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    await waitFor(() => expect(tile('e')).toBeTruthy())
  })

  it('moves the focus with the arrow keys and opens an asset with Enter', async () => {
    timelineApi({ 'GET /api/assets/b': () => apiError(404, 'asset_not_found') })
    const { router, user } = renderApp('/')
    await waitFor(() => expect(tile('e')).toBeTruthy())
    expect(tile('a')?.tabIndex).toBe(0)
    expect(tile('b')?.tabIndex).toBe(-1)

    tile('a')?.focus()
    await user.keyboard('{ArrowRight}')
    expect(document.activeElement).toBe(tile('b'))
    expect(tile('b')?.tabIndex).toBe(0)
    await user.keyboard('{ArrowLeft}{ArrowLeft}')
    expect(document.activeElement).toBe(tile('a'))
    await user.keyboard('{ArrowDown}')
    expect(document.activeElement).toBe(tile('d'))

    tile('b')?.focus()
    await user.keyboard('{Enter}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('shows the favourites by month and opens one in a viewer of the favourites', async () => {
    mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/timeline/buckets?scope=all&view=favourites': () => json(200, [{ month: '2024-06', count: 1 }]),
      'GET /api/timeline?scope=all&month=2024-06&view=favourites': () => json(200, june.slice(0, 1)),
      'GET /api/timeline/buckets?scope=shared&view=favourites': () => json(200, []),
      'GET /api/assets/a': () => json(200, detail(june[0] ?? entry('a', '2024-06'))),
    })
    const { router, user } = renderApp('/favourites')
    await waitFor(() => expect(tile('a')).toBeTruthy())
    expect(tile('b')).toBeNull()

    await user.click(tile('a') ?? document.body)
    await waitFor(() => expect(router.state.location.pathname).toBe('/favourites/a'))
    await screen.findByRole('dialog')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/favourites'))

    await user.click(screen.getByRole('button', { name: m.scope_shared() }))
    await waitFor(() => expect(router.state.location.search).toEqual({ scope: 'shared' }))
    expect(router.state.location.pathname).toBe('/favourites')
    expect(await screen.findByText(m.favourites_empty_title())).toBeTruthy()
  })

  it('takes picked assets out of the archive', async () => {
    let restored = false
    const calls = mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal]),
      'GET /api/libraries/shared/invitations': () => json(200, []),
      'GET /api/timeline/buckets?scope=all&view=archive': () => json(200, [{ month: '2024-05', count: 2 }]),
      'GET /api/timeline?scope=all&month=2024-05&view=archive': () => json(200, restored ? may.slice(1) : may),
      'POST /api/commands': (call) => {
        restored = true
        return applied(call)
      },
    })
    const { user } = renderApp('/archive')
    await waitFor(() => expect(tile('e')).toBeTruthy())

    tile('d')?.focus()
    await user.keyboard(' ')
    await user.click(await screen.findByRole('button', { name: m.action_unarchive() }))

    expect(commandsIn(calls)).toEqual([{ type: 'setArchived', assetIds: ['d'], archived: false }])
    await waitFor(() => expect(tile('d')).toBeNull())
  })
})
