import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { albumOf, ownItem, sharedItem } from '@/test/albums'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { withResizeObserver, withWindowLayout } from '@/test/layout'
import { ben, bucket, detail, entry, personal, shared, summary } from '@/test/timeline'

let resize: () => void

beforeEach(() => {
  withWindowLayout(1200, 800)
  resize = withResizeObserver()
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

type Handlers = Parameters<typeof mockApi>[0]

const june = ['a', 'b', 'c', 'd'].map((id, index) => entry(id, '2024-06', 20 - index))

/** The timeline of `assets` and what it tells of each. */
function photosApi(assets: readonly TimelineAsset[], handlers: Handlers = {}) {
  return mockApi({
    ...shellApi(),
    ...serverApi,
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', assets.length)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, assets),
    'POST /api/assets/labels': () => json(200, []),
    'POST /api/commands': applied,
    ...Object.fromEntries(assets.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    ...handlers,
  })
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
const title = (count: number) => m.compare_title({ count, shown: String(count) })
const name = (number: number) => m.compare_photo({ number })
const panes = () => [...document.querySelectorAll<HTMLElement>('section[aria-current]')]
const numbers = () => panes().map((pane) => pane.getAttribute('aria-label')?.split(',')[0])
const focused = () => document.activeElement?.getAttribute('aria-label')?.split(',')[0]
const dialog = (count: number) => screen.findByRole('dialog', { name: title(count) })
const widthOf = (number: number) =>
  Number.parseFloat(
    screen.getByRole('img', { name: name(number) }).querySelector<HTMLElement>('[style]')?.style.width ?? '',
  )

async function select(user: ReturnType<typeof renderApp>['user'], ids: readonly string[]) {
  await waitFor(() => expect(tile(ids[0] ?? '')).toBeTruthy())
  for (const id of ids) {
    act(() => tile(id)?.focus())
    await user.keyboard(' ')
  }
}

/** Opens the comparison of `ids` with its key. */
async function openComparison(ids: readonly string[], path = '/') {
  const app = renderApp(path)
  await select(app.user, ids)
  await app.user.keyboard('k')
  await dialog(ids.length)
  act(resize)
  await waitFor(() => expect(panes()).toHaveLength(ids.length))
  return app
}
const keep = async (user: ReturnType<typeof renderApp>['user']) =>
  user.click(screen.getByRole('button', { name: m.compare_keep() }))
const asked = (count: number) =>
  screen.findByRole('alertdialog', { name: m.compare_finish_title({ count, shown: String(count) }) })

describe('starting a comparison', () => {
  it('opens from the menu of the selection, in the order of the photos', async () => {
    photosApi(june)
    const { user } = renderApp('/')
    await select(user, ['c', 'a'])
    await user.click(within(await screen.findByRole('toolbar')).getByRole('button', { name: m.menu_more() }))
    const item = await screen.findByRole('menuitem', { name: m.compare() })
    expect(item.getAttribute('aria-keyshortcuts')).toBe('K')
    await user.click(item)
    await dialog(2)
    act(resize)
    await waitFor(() => expect(numbers()).toEqual([name(1), name(2)]))
    await waitFor(() => expect(focused()).toBe(name(1)))
  })

  it('says why a video cannot be compared, and does not offer it in the menu', async () => {
    photosApi([entry('v', '2024-06', 18, { kind: 'video', durationMs: 3000 }), ...june])
    const { user } = renderApp('/')
    await select(user, ['v'])
    await user.keyboard('k')
    expect(await screen.findByText(m.compare_videos({ count: 1, shown: '1' }))).toBeTruthy()
    await user.click(within(await screen.findByRole('toolbar')).getByRole('button', { name: m.menu_more() }))
    await screen.findByRole('menu')
    expect(screen.queryByRole('menuitem', { name: m.compare() })).toBeNull()
    expect(screen.queryByRole('menuitem', { name: m.compare_nearby() })).toBeNull()

    await user.keyboard('{Escape}')
    await select(user, ['a'])
    await user.keyboard('k')
    expect(await screen.findByText(m.compare_too_few({ least: 2, most: 12 }))).toBeTruthy()
  })

  it('takes twelve and refuses thirteen', async () => {
    const many = Array.from({ length: 13 }, (_, index) => entry(`p${index}`, '2024-06', 20 - index))
    photosApi(many)
    const { user } = renderApp('/')
    const ids = many.map(({ id }) => id)
    await select(user, ids)
    await user.keyboard('k')
    expect(await screen.findByText(m.compare_too_many({ most: 12, shown: '13' }))).toBeTruthy()
    act(() => tile('p12')?.focus())
    await user.keyboard(' k')
    await dialog(12)
    act(resize)
    await waitFor(() => expect(panes()).toHaveLength(12))
  })

  it('leaves videos out and says so, and compares a Live Photo by its photo', async () => {
    photosApi([
      entry('a', '2024-06', 20, { livePhoto: true }),
      entry('b', '2024-06', 19),
      entry('v', '2024-06', 18, { kind: 'video', durationMs: 3000 }),
    ])
    const { user } = renderApp('/')
    await select(user, ['a', 'b', 'v'])
    await user.keyboard('k')
    await dialog(2)
    expect(await screen.findByText(m.compare_videos({ count: 1, shown: '1' }))).toBeTruthy()
    expect(document.querySelector('[role=dialog] video')).toBeNull()
  })

  it('compares every shot of a burst, of which the timeline shows one', async () => {
    const burst = { id: 'stack-1', size: 3 }
    const shots = ['a0', 'a', 'a2'].map((id) => entry(id, '2024-06', 20, { stack: burst }))
    const calls = photosApi([entry('a', '2024-06', 20, { stack: burst })], {
      ...Object.fromEntries(shots.map((shot) => [`GET /api/assets/${shot.id}`, () => json(200, detail(shot))])),
      'GET /api/timeline/stacks/stack-1?scope=all': () =>
        json(200, { id: 'stack-1', coverAssetId: 'a', assets: shots }),
    })
    const { user } = renderApp('/')
    await select(user, ['a'])
    await user.keyboard('k')
    await dialog(3)
    act(resize)
    await waitFor(() => expect(panes()).toHaveLength(3))
    await user.keyboard('x')
    await keep(user)
    await user.click(
      within(await asked(1)).getByRole('button', { name: m.compare_finish_trash({ count: 1, shown: '1' }) }),
    )
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['a0'] }]))
  })
})

describe('comparing a photo with similar ones', () => {
  const nearby = (ids: readonly string[]) => () => json(200, june.filter(({ id }) => ids.includes(id)).toReversed())

  it('starts with K at the tile with the focus, which the comparison begins at', async () => {
    photosApi(june, { 'GET /api/assets/b/nearby': nearby(['a', 'b', 'c']) })
    const { user } = renderApp('/')
    await waitFor(() => expect(tile('b')).toBeTruthy())
    act(() => tile('b')?.focus())
    await user.keyboard('k')
    await dialog(3)
    act(resize)
    await waitFor(() => expect(numbers()).toEqual([name(1), name(2), name(3)]))
    await waitFor(() => expect(focused()).toBe(name(2)))
  })

  it('is in the menu of a tile and says when there are none', async () => {
    const calls = photosApi(june, { 'GET /api/assets/a/nearby': nearby(['a']) })
    const { user } = renderApp('/')
    await waitFor(() => expect(tile('a')).toBeTruthy())
    fireEvent.contextMenu(tile('a') ?? document.body)
    const item = await screen.findByRole('menuitem', { name: m.compare_nearby() })
    expect(item.getAttribute('aria-keyshortcuts')).toBe('K')
    await user.click(item)
    expect(await screen.findByText(m.compare_nearby_none())).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()

    // They may have been added since.
    act(() => tile('a')?.focus())
    await user.keyboard('k')
    await waitFor(() => expect(calls.filter(({ path }) => path.endsWith('/nearby'))).toHaveLength(2))
  })

  it('says when they cannot be looked for', async () => {
    photosApi(june, { 'GET /api/assets/a/nearby': () => apiError(404, 'asset_not_found') })
    const { user } = renderApp('/')
    await select(user, ['a'])
    await user.keyboard('k')
    expect(await screen.findByText(m.error_asset_not_found())).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('opens over the viewer, which stays where it was', async () => {
    photosApi(june, { 'GET /api/assets/b/nearby': nearby(['b', 'c']) })
    const { user, router } = renderApp('/photos/b')
    const viewer = await screen.findByRole('dialog')
    await waitFor(() => expect(within(viewer).getByRole('button', { name: m.menu_more() })).toBeTruthy())
    await user.click(within(viewer).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_view() }))
    // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
    fireEvent.click(await screen.findByRole('menuitem', { name: m.compare_nearby() }))
    await dialog(2)
    act(resize)
    await waitFor(() => expect(focused()).toBe(name(2)))
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(focused()).toBe(name(1)))

    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: title(2) })).toBeNull())
    expect(router.state.location.pathname).toBe('/photos/b')
  })

  it('leads the viewer on when its photo was moved to the trash', async () => {
    const calls = photosApi(june, { 'GET /api/assets/b/nearby': nearby(['b', 'c']) })
    const { user, router } = renderApp('/photos/b')
    const viewer = await screen.findByRole('dialog')
    await waitFor(() => expect(within(viewer).getByRole('button', { name: m.menu_more() })).toBeTruthy())
    await user.keyboard('k')
    await dialog(2)
    act(resize)
    await waitFor(() => expect(focused()).toBe(name(2)))
    await user.keyboard('x')
    await keep(user)
    await user.click(
      within(await asked(1)).getByRole('button', { name: m.compare_finish_trash({ count: 1, shown: '1' }) }),
    )
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['b'] }])
  })
})

describe('comparing', () => {
  it('moves the focus, and takes a photo out without a change of the library', async () => {
    const calls = photosApi(june)
    const { user } = await openComparison(['a', 'b', 'c', 'd'])
    await waitFor(() => expect(focused()).toBe(name(1)))
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(focused()).toBe(name(2)))
    await user.keyboard('x')
    await dialog(3)
    expect(numbers()).toEqual([name(1), name(3), name(4)])
    await waitFor(() => expect(focused()).toBe(name(3)))

    await user.keyboard('{Shift>}X{/Shift}')
    await dialog(4)
    await waitFor(() => expect(focused()).toBe(name(2)))
    await user.click(within(panes()[3] ?? document.body).getByRole('button', { name: m.compare_take_out() }))
    await user.click(await screen.findByRole('button', { name: m.compare_bring_back({ number: 4 }) }))
    await dialog(4)
    expect(commandsIn(calls)).toEqual([])
  })

  it('keeps the last photo and says so', async () => {
    photosApi(june)
    const { user } = await openComparison(['a', 'b'])
    await user.keyboard('xx')
    expect(await screen.findByText(m.compare_last())).toBeTruthy()
    expect(numbers()).toEqual([name(2)])
  })

  it('zooms every photo alike', async () => {
    photosApi(june)
    const { user } = await openComparison(['a', 'b', 'c'])
    act(resize)
    const before = widthOf(1)
    await user.keyboard('+')
    expect(widthOf(1)).toBeGreaterThan(before)
    expect(widthOf(2)).toBe(widthOf(1))
    expect(widthOf(3)).toBe(widthOf(1))
    fireEvent.wheel(screen.getByRole('img', { name: name(2) }), { deltaY: -100, clientX: 200, clientY: 200 })
    expect(widthOf(3)).toBe(widthOf(2))
    // The view stays when a photo goes.
    const zoomed = screen.getByRole('button', { name: m.zoom_reset() }).textContent
    await user.keyboard('x')
    expect(screen.getByRole('button', { name: m.zoom_reset() }).textContent).not.toBe(m.zoom_fit())
    expect(zoomed).not.toBe(m.zoom_fit())
  })

  it('shows only as many photos at full size as there is memory for, that with the focus among them', async () => {
    const large = Array.from({ length: 12 }, (_, index) => entry(`p${index}`, '2024-06', 20 - index))
    photosApi(
      large,
      Object.fromEntries(
        large.map((asset) => [
          `GET /api/assets/${asset.id}`,
          () => json(200, detail(asset, { width: 8064, height: 6048 })),
        ]),
      ),
    )
    const { user } = await openComparison(large.map(({ id }) => id))
    await user.keyboard('z')
    const withheld = () => screen.queryAllByText(m.zoom_full_memory())
    await waitFor(() => expect(withheld()).toHaveLength(6))
    expect(document.querySelectorAll('section img[src*="/original"]')).toHaveLength(6)
    await user.keyboard('{ArrowDown}{ArrowDown}{ArrowDown}')
    const current = document.querySelector<HTMLElement>('section[aria-current=true]') ?? document.body
    expect(within(current).queryByText(m.zoom_full_memory())).toBeNull()
    expect(withheld()).toHaveLength(6)
  })

  it('gives stars and favourites to the photo with the focus alone, and nothing while a key is held for the browser', async () => {
    const calls = photosApi(june, {
      'POST /api/assets/labels': () => json(200, [{ assetId: 'b', rating: null, keywords: [] }]),
    })
    const { user } = await openComparison(['a', 'b'])
    await user.keyboard('{ArrowRight}4f{Control>}x{/Control}')
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setRating', assetIds: ['b'], rating: 4 },
        { type: 'setFavourite', assetIds: ['b'], favourite: true },
      ]),
    )
    expect(panes()).toHaveLength(2)
  })

  it('names stars and favourites of a photo for screen readers', async () => {
    photosApi(june, {
      'GET /api/assets/a': () => json(200, detail(june[0] ?? entry('a', '2024-06'), { favourite: true, rating: 3 })),
    })
    await openComparison(['a', 'b'])
    const label = panes()[0]?.getAttribute('aria-label')
    expect(label).toContain(m.tile_favourite())
    expect(label).toContain(m.rating_stars({ count: 3 }))
  })

  it('offers what the keys do in the menu of a photo, which gives the focus back', async () => {
    photosApi(june)
    const { user } = await openComparison(['a', 'b', 'c'])
    await user.click(within(panes()[1] ?? document.body).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.compare_take_out() }))
    await dialog(2)
    expect(numbers()).toEqual([name(1), name(3)])
  })

  it('shows its shortcuts, whose keys do nothing to the photos', async () => {
    const calls = photosApi(june)
    const { user } = await openComparison(['a', 'b'])
    await user.keyboard('?')
    const help = await screen.findByRole('dialog', { name: m.shortcuts_title() })
    expect(within(help).getByText(m.compare_take_out())).toBeTruthy()
    await user.keyboard('xf')
    expect(panes()).toHaveLength(2)
    expect(commandsIn(calls)).toEqual([])
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.shortcuts_title() })).toBeNull())
    expect(await dialog(2)).toBeTruthy()
  })

  it('shows two at a time where there is no room for more', async () => {
    vi.spyOn(window, 'matchMedia').mockImplementation((query) => {
      const list = new EventTarget() as MediaQueryList
      return Object.assign(list, { matches: query.includes('767px'), media: query, onchange: null })
    })
    photosApi(june)
    const { user } = renderApp('/')
    await select(user, ['a', 'b', 'c', 'd'])
    await user.keyboard('k')
    await dialog(4)
    act(resize)
    await waitFor(() => expect(numbers()).toEqual([name(1), name(2)]))
    expect(screen.getByText(m.compare_position({ from: '1', to: '2', total: '4' }))).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.compare_next() }))
    expect(numbers()).toEqual([name(3), name(4)])
    expect(screen.getByRole('button', { name: m.compare_next() }).hasAttribute('disabled')).toBe(true)
    await user.click(screen.getByRole('button', { name: m.compare_previous() }))
    expect(numbers()).toEqual([name(1), name(2)])
  })
})

describe('photos that change meanwhile', () => {
  it('leaves out one that is gone from the start and says so', async () => {
    photosApi(june, { 'GET /api/assets/b': () => apiError(404, 'asset_not_found') })
    const { user } = renderApp('/')
    await select(user, ['a', 'b', 'c'])
    await user.keyboard('k')
    await dialog(2)
    act(resize)
    expect(await screen.findByText(m.compare_gone({ count: 1, shown: '1' }))).toBeTruthy()
    await waitFor(() => expect(numbers()).toEqual([name(1), name(3)]))
  })

  it('leaves out one that lies in the trash, and closes when none is left', async () => {
    const trashed = (id: string) => () => json(200, detail(entry(id, '2024-06'), { trashedAt: '2026-12-28T10:00:00Z' }))
    photosApi(june, { 'GET /api/assets/a': trashed('a'), 'GET /api/assets/b': trashed('b') })
    const { user } = renderApp('/')
    await select(user, ['a', 'b'])
    await user.keyboard('k')
    expect(await screen.findByText(m.compare_gone({ count: 2, shown: '2' }))).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('says when one could not be loaded, and tries again', async () => {
    let broken = true
    photosApi(june, {
      'GET /api/assets/b': () => (broken ? apiError(400, 'invalid') : json(200, detail(entry('b', '2024-06')))),
    })
    const { user } = await openComparison(['a', 'b'])
    const retry = within(panes()[1] ?? document.body).getByRole('button', { name: m.error_retry() })
    broken = false
    await user.click(retry)
    expect(await screen.findByRole('img', { name: name(2) })).toBeTruthy()
  })
})

describe('keeping these', () => {
  it('closes at once when nothing was taken out', async () => {
    const calls = photosApi(june)
    const { user } = await openComparison(['a', 'b'])
    await keep(user)
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(screen.queryByRole('alertdialog')).toBeNull()
    expect(commandsIn(calls)).toEqual([])
  })

  it('leaves everything in the library when told so, or when cancelled or closed', async () => {
    const calls = photosApi(june)
    const { user } = await openComparison(['a', 'b', 'c'])
    await user.keyboard('x')
    await keep(user)
    await user.click(within(await asked(1)).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(await dialog(2)).toBeTruthy()

    await keep(user)
    await user.click(within(await asked(1)).getByRole('button', { name: m.compare_finish_leave() }))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: title(2) })).toBeNull())
    expect(commandsIn(calls)).toEqual([])
  })

  it('moves exactly those taken out to the trash, and back', async () => {
    const calls = photosApi(june)
    const { user } = await openComparison(['a', 'b', 'c', 'd'])
    await user.keyboard('x{ArrowRight}x')
    await keep(user)
    await user.click(
      within(await asked(2)).getByRole('button', { name: m.compare_finish_trash({ count: 2, shown: '2' }) }),
    )
    expect(await screen.findByText(m.compare_trashed({ count: 2, shown: '2' }))).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'trash', assetIds: ['a', 'c'] },
        { type: 'restore', assetIds: ['a', 'c'] },
      ]),
    )
  })

  it('stays open when the server refuses', async () => {
    photosApi(june, { 'POST /api/commands': () => apiError(403, 'forbidden') })
    const { user } = await openComparison(['a', 'b', 'c'])
    await user.keyboard('x')
    await keep(user)
    await user.click(
      within(await asked(1)).getByRole('button', { name: m.compare_finish_trash({ count: 1, shown: '1' }) }),
    )
    await waitFor(() => expect(document.querySelector('[data-sonner-toast]')).toBeTruthy())
    expect(screen.queryByText(m.compare_trashed({ count: 1, shown: '1' }))).toBeNull()
    expect(await asked(1)).toBeTruthy()
  })

  it('warns that photos of the shared library go for everyone', async () => {
    photosApi(june.map((asset) => ({ ...asset, libraryId: shared.id })))
    const { user } = await openComparison(['a', 'b'])
    await user.keyboard('x')
    await keep(user)
    expect(within(await asked(1)).getByText(m.trash_confirm_shared(), { exact: false })).toBeTruthy()
  })
})

describe('in an album of somebody else', () => {
  const picnic = albumOf({ id: 'p', name: 'Picnic', assetCount: 3, owner: ben, role: 'viewer', memberCount: 1 })
  const albumApi = (items: unknown[]) =>
    photosApi(june, {
      'GET /api/albums': () => json(200, [picnic]),
      'GET /api/albums/p': () => json(200, picnic),
      'GET /api/albums/p/members': () => json(200, []),
      'GET /api/albums/p/assets': () => json(200, { items, hasMore: false }),
    })

  it('compares photos the user may only see, which cannot be marked or trashed', async () => {
    const calls = albumApi([sharedItem('x', ben), sharedItem('y', ben)])
    const { user } = await openComparison(['x', 'y'], '/albums/p')
    await user.keyboard('z')
    expect(await screen.findAllByText(m.zoom_full_album())).toHaveLength(2)
    await user.keyboard('4')
    expect(await screen.findByText(m.stars_not_own())).toBeTruthy()
    await user.keyboard('f')
    expect(await screen.findByText(m.favourites_not_own())).toBeTruthy()
    await user.keyboard('x')
    await keep(user)
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([])
    expect(calls.some(({ path }) => path === '/api/assets/x')).toBe(false)
  })

  it('trashes only the own one of those taken out, and says what stays', async () => {
    const calls = albumApi([
      ownItem(summary(june[0] ?? entry('a', '2024-06'))),
      sharedItem('x', ben),
      sharedItem('y', ben),
    ])
    const { user } = await openComparison(['a', 'x', 'y'], '/albums/p')
    await user.keyboard('xx')
    await keep(user)
    const question = await asked(1)
    expect(
      within(question).getByText(m.compare_finish_foreign({ count: 1, shown: '1' }), { exact: false }),
    ).toBeTruthy()
    await user.click(within(question).getByRole('button', { name: m.compare_finish_trash({ count: 1, shown: '1' }) }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['a'] }]))
  })
})
