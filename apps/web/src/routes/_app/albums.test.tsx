import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Album } from '@/lib/api/schema.gen'
import { ASSETS_TYPE } from '@/lib/asset-drag'
import { m } from '@/paraglide/messages'
import { albumOf, ownItem } from '@/test/albums'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { detail, entry, personal, summary, withLayoutWidth } from '@/test/timeline'

const NEW_ID = '01890a5d-ac96-774b-bcce-b302099a8199'

vi.mock('@/lib/uuid', () => ({ uuidv7: () => '01890a5d-ac96-774b-bcce-b302099a8199' }))

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  localStorage.clear()
  vi.unstubAllGlobals()
})

const summer = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8100',
  name: 'Summer',
  assetCount: 3,
  coverAssetId: 'c',
  createdAt: '2026-01-01T00:00:00Z',
})
const empty = albumOf({
  ...summer,
  id: '01890a5d-ac96-774b-bcce-b302099a8101',
  name: 'Empty',
  assetCount: 0,
  coverAssetId: null,
})
const entries = [entry('a', '2024-05', 1), entry('b', '2024-05', 2), entry('c', '2024-06', 3)]

function albumsApi(overrides: Record<string, Parameters<typeof mockApi>[0][string]> = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/albums': () => json(200, [summer, empty]),
    [`GET /api/albums/${summer.id}/assets?offset=0&limit=200`]: () =>
      json(200, { items: entries.map((asset) => ownItem(summary(asset))), hasMore: false }),
    [`GET /api/albums/${empty.id}/assets?offset=0&limit=200`]: () => json(200, { items: [], hasMore: false }),
    'POST /api/commands': applied,
    ...overrides,
  })
}

/** The album's card on the page, not its entry in the sidebar. */
const card = async (name: string) =>
  (await within(await screen.findByRole('main')).findByText(name)).closest('li') ?? document.body
const dialog = () => screen.findByRole('dialog')

describe('albums', () => {
  it('shows each album with its cover and how many items it holds', async () => {
    albumsApi()
    renderApp('/albums')

    const first = await card('Summer')
    expect(within(first).getByText(m.timeline_count({ count: 3, shown: '3' }))).toBeTruthy()
    expect(first.querySelector('img')?.getAttribute('src')).toBe('/api/assets/c/thumbnail')
    expect((await card('Empty')).querySelector('img')).toBeNull()
  })

  it('shows the albums before all are counted, and a missing count never as an empty album', async () => {
    const smart = albumOf({ ...summer, id: '01890a5d-ac96-774b-bcce-b302099a8102', name: 'Lake', smart: true })
    const uncounted = { ...smart, assetCount: 0, counted: false, coverAssetId: null, newestLocal: null }
    let count: () => void = () => {}
    const counting = new Promise<void>((resolve) => (count = resolve))
    albumsApi({
      'GET /api/albums': () => counting.then(() => json(200, [summer, smart])),
      'GET /api/albums?counted=known': () => json(200, [summer, uncounted]),
      [`GET /api/albums/${smart.id}/assets?offset=0&limit=200`]: () =>
        json(200, { items: entries.map((asset) => ownItem(summary(asset))), hasMore: false }),
    })
    const { router } = renderApp('/albums')
    const three = m.timeline_count({ count: 3, shown: '3' })
    const none = m.timeline_count({ count: 0, shown: '0' })

    expect(within(await card('Summer')).getByText(three)).toBeTruthy()
    expect(within(await card('Lake')).getByText(m.ui_loading())).toBeTruthy()
    await act(() => router.navigate({ to: '/albums/$albumId', params: { albumId: smart.id } }))
    expect(await screen.findByRole('heading', { level: 2, name: 'Lake' })).toBeTruthy()
    expect(screen.queryByText(none)).toBeNull()

    act(() => count())

    expect(await screen.findByText(three)).toBeTruthy()
    await act(() => router.navigate({ to: '/albums' }))
    expect(within(await card('Lake')).getByText(three)).toBeTruthy()
    expect((await card('Lake')).querySelector('img')?.getAttribute('src')).toBe('/api/assets/c/thumbnail')
  })

  it('leads to the first album where there is none', async () => {
    albumsApi({ 'GET /api/albums': () => json(200, []) })
    const { user } = renderApp('/albums')
    expect(await screen.findByText(m.albums_empty_title())).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.album_new() }))
    expect(await screen.findByRole('dialog', { name: m.album_new() })).toBeTruthy()
  })

  it('has the menu of the album at the head of its page', async () => {
    albumsApi()
    const { user } = renderApp(`/albums/${summer.id}`)

    await user.pointer({ keys: '[MouseRight]', target: await screen.findByRole('heading', { name: 'Summer' }) })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_rename() }))
    expect(await screen.findByRole('dialog', { name: m.album_rename_title() })).toBeTruthy()
  })

  it('creates an album under a name it checks first, then opens it', async () => {
    const lake: Album = { ...empty, id: NEW_ID, name: 'Lake' }
    const calls = albumsApi({
      'GET /api/albums': () => json(200, commandsIn(calls).length > 0 ? [summer, lake] : [summer]),
      [`GET /api/albums/${NEW_ID}/assets?offset=0&limit=200`]: () => json(200, { items: [], hasMore: false }),
    })
    const { router, user } = renderApp('/albums')

    await user.click(await screen.findByRole('button', { name: m.albums_add() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_new() }))
    await user.click(within(await dialog()).getByRole('button', { name: m.album_create() }))
    expect(await screen.findByText(m.name_missing())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])

    await user.type(within(await dialog()).getByLabelText(m.name()), '  Lake {Enter}')

    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${NEW_ID}`))
    expect(commandsIn(calls)).toEqual([{ type: 'createAlbum', albumId: NEW_ID, name: 'Lake' }])
    expect(await screen.findByRole('heading', { level: 2, name: 'Lake' })).toBeTruthy()
  })

  it('offers the same behind the button and in the context menu, and no opening on the album’s own page', async () => {
    albumsApi()
    const { router, user } = renderApp('/albums')
    const entries = async () => (await screen.findAllByRole('menuitem')).map((entry) => entry.textContent)
    const closeMenu = async () => {
      await user.keyboard('{Escape}')
      await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    }
    const all = [
      m.menu_open(),
      m.slideshow(),
      m.pin_add(),
      m.menu_album_rename(),
      m.menu_album_members(),
      m.menu_album_share(),
      m.menu_album_delete(),
    ]

    await user.click(within(await card('Summer')).getByRole('button', { name: m.album_actions() }))
    expect(await entries()).toEqual(all)
    await closeMenu()
    await user.pointer({ keys: '[MouseRight]', target: await card('Summer') })
    expect(await entries()).toEqual(all)
    await user.click(await screen.findByRole('menuitem', { name: m.menu_open() }))

    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}`))
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    // What the page has buttons for is not repeated.
    expect(await entries()).toEqual([m.pin_add(), m.menu_album_rename(), m.menu_album_members(), m.menu_album_delete()])
    await closeMenu()
    expect(screen.getByRole('button', { name: m.album_share() })).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.slideshow() }))
    expect(await screen.findByRole('dialog', { name: m.slideshow() })).toBeTruthy()
  })

  it('has no slideshow and no order for an album without photos', async () => {
    albumsApi()
    renderApp(`/albums/${empty.id}`)
    await screen.findByRole('heading', { level: 2, name: 'Empty' })
    expect(screen.getByRole('button', { name: m.album_share() })).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.slideshow() })).toBeNull()
    expect(screen.queryByRole('button', { name: m.sort_label() })).toBeNull()
  })

  it('renames and, once confirmed, deletes an album from its menu', async () => {
    const calls = albumsApi()
    const { user } = renderApp('/albums')

    await user.click(within(await card('Summer')).getByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_rename() }))
    const name = within(await dialog()).getByLabelText(m.name())
    await user.clear(name)
    await user.type(name, 'Summer 2024{Enter}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    await user.click(within(await card('Summer')).getByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_delete() }))
    const confirm = await screen.findByRole('alertdialog')
    expect(within(confirm).getByText(m.album_delete_title({ album: 'Summer' }))).toBeTruthy()
    await user.click(within(confirm).getByRole('button', { name: m.album_delete() }))

    expect(await screen.findByText(m.album_deleted())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      { type: 'renameAlbum', albumId: summer.id, name: 'Summer 2024' },
      { type: 'deleteAlbum', albumId: summer.id },
    ])
  })

  it('renames and, once confirmed, deletes an album from its context menu', async () => {
    const calls = albumsApi()
    const { user } = renderApp('/albums')

    await user.pointer({ keys: '[MouseRight]', target: await card('Summer') })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_rename() }))
    const name = within(await dialog()).getByLabelText(m.name())
    await user.clear(name)
    await user.type(name, 'Summer 2024{Enter}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    await user.pointer({ keys: '[MouseRight]', target: await card('Summer') })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_delete() }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([{ type: 'renameAlbum', albumId: summer.id, name: 'Summer 2024' }])

    within(await card('Summer'))
      .getByRole('link')
      .focus()
    await user.keyboard('{Shift>}{F10}{/Shift}')
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_delete() }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.album_delete() }))

    expect(await screen.findByText(m.album_deleted())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      { type: 'renameAlbum', albumId: summer.id, name: 'Summer 2024' },
      { type: 'deleteAlbum', albumId: summer.id },
    ])
  })

  it('keeps a rename dialog open with the reason when the name is taken', async () => {
    albumsApi({ 'POST /api/commands': () => apiError(409, 'album_exists') })
    const { user } = renderApp('/albums')

    await user.click(within(await card('Summer')).getByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_rename() }))
    await user.type(within(await dialog()).getByLabelText(m.name()), ' again{Enter}')

    expect(await screen.findByText(m.error_album_exists())).toBeTruthy()
    expect(screen.getByRole('dialog')).toBeTruthy()
  })
})

describe('an album', () => {
  it('removes picked assets from the album', async () => {
    const calls = albumsApi()
    const { user } = renderApp(`/albums/${summer.id}`)

    const tile = await waitFor(() => document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? Promise.reject())
    await user.click(within(tile.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
    await user.click(
      within(await screen.findByRole('toolbar', { name: m.selection_label() })).getByRole('button', {
        name: m.album_remove(),
      }),
    )

    expect(await screen.findByText(m.album_removed({ count: 1, shown: '1' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'removeFromAlbum', albumId: summer.id, assetIds: ['b'] }])
  })

  it('has removing in place of the favourites in the bar, which the menu and the key still set', async () => {
    const calls = albumsApi({ 'GET /api/assets/b': () => json(200, detail(entry('b', '2024-05', 2))) })
    const { user } = renderApp(`/albums/${summer.id}`)
    const tile = await waitFor(() => document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? Promise.reject())
    await user.click(within(tile.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
    const bar = await screen.findByRole('toolbar', { name: m.selection_label() })
    expect(within(bar).getByRole('button', { name: m.album_remove() })).toBeTruthy()
    expect(within(bar).queryByRole('button', { name: m.action_favourite() })).toBeNull()

    await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
    expect(await screen.findByRole('menuitem', { name: m.action_favourite() })).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.keyboard('f')
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setFavourite', assetIds: ['b'], favourite: true }]))
  })

  it('removes the asset of a tile from the album through its context menu', async () => {
    const calls = albumsApi(
      Object.fromEntries(entries.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    )
    const { user } = renderApp(`/albums/${summer.id}`)
    const tile = await waitFor(() => document.querySelector<HTMLElement>('[data-asset-id="c"]') ?? Promise.reject())

    await user.pointer({ keys: '[MouseRight]', target: tile })
    await user.click(await screen.findByRole('menuitem', { name: m.album_remove() }))

    expect(await screen.findByText(m.album_removed({ count: 1, shown: '1' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'removeFromAlbum', albumId: summer.id, assetIds: ['c'] }])
  })

  it('lets a tile be dragged onto another album', async () => {
    const calls = albumsApi()
    renderApp(`/albums/${summer.id}`)
    const tile = await waitFor(() => document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? Promise.reject())
    const transfer = new DataTransfer()

    fireEvent.pointerDown(tile, { pointerType: 'mouse' })
    fireEvent.dragStart(tile, { dataTransfer: transfer })
    const other = await screen.findByRole('link', { name: empty.name })
    fireEvent.dragEnter(other, { dataTransfer: transfer })
    fireEvent.drop(other, { dataTransfer: transfer })

    expect(await screen.findByText(m.album_added({ album: empty.name }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'addToAlbum', albumId: empty.id, assetIds: ['b'] }])
    expect(transfer.getData(ASSETS_TYPE)).toBe('["b"]')
  })

  it('opens an asset in a viewer that steps through the album in its order', async () => {
    albumsApi(
      Object.fromEntries(entries.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    )
    const { router, user } = renderApp(`/albums/${summer.id}`)

    await user.click(
      await waitFor(() => document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? Promise.reject()),
    )
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}/b`))
    await screen.findByRole('dialog')
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}/c`))
    expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}`))
  })

  it('shows the photos in the chosen order, which each album remembers for itself, also in the viewer', async () => {
    const newest = entries.toReversed()
    albumsApi({
      [`GET /api/albums/${summer.id}/assets?order=newest&offset=0&limit=200`]: () =>
        json(200, { items: newest.map((asset) => ownItem(summary(asset))), hasMore: false }),
      ...Object.fromEntries(entries.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    })
    const { router, user } = renderApp(`/albums/${summer.id}`)
    const shown = () =>
      [...document.querySelectorAll('[data-asset-id]')].map((tile) => tile.getAttribute('data-asset-id'))
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']))

    await user.click(screen.getByRole('button', { name: m.sort_label() }))
    await user.click(await screen.findByRole('menuitemradio', { name: m.sort_newest() }))
    await waitFor(() => expect(shown()).toEqual(['c', 'b', 'a']))
    expect(Object.entries(localStorage)).toEqual([[`elea-album-order-${summer.id}`, 'newest']])

    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    await screen.findByRole('dialog')
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}/a`))
  })

  it('has the owner choose the cover in the menu of a photo and give the choice back, also in the viewer', async () => {
    let album = summer
    const calls = albumsApi({
      'GET /api/albums': () => json(200, [album]),
      'GET /api/assets/a': () => json(200, detail(entries[0] ?? entry('a', '2024-05'))),
    })
    const { router, user } = renderApp(`/albums/${summer.id}`)
    const tile = await waitFor(() => document.querySelector<HTMLElement>('[data-asset-id="a"]') ?? Promise.reject())

    fireEvent.contextMenu(tile)
    album = { ...summer, coverAssetId: 'a', coverChosen: true }
    await user.click(await screen.findByRole('menuitem', { name: m.album_cover_choose() }))
    expect(await screen.findByText(m.album_cover_chosen())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'setAlbumCover', albumId: summer.id, assetId: 'a' }])

    await act(() => router.navigate({ to: '/albums/$albumId/$assetId', params: { albumId: summer.id, assetId: 'a' } }))
    await user.click(await screen.findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.album_cover_automatic() }))
    await waitFor(() =>
      expect(commandsIn(calls).at(-1)).toEqual({ type: 'setAlbumCover', albumId: summer.id, assetId: null }),
    )
  })

  it('offers no cover for several photos at once, and none to a member', async () => {
    const shared = { ...summer, role: 'contributor' as const }
    let album = summer
    albumsApi({
      'GET /api/albums': () => json(200, [album]),
      'GET /api/assets/a': () => json(200, detail(entries[0] ?? entry('a', '2024-05'))),
    })
    const { user } = renderApp(`/albums/${summer.id}`)
    const tile = (id: string) =>
      waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject())
    for (const id of ['a', 'b']) {
      const beside = (await tile(id)).parentElement ?? document.body
      await user.click(within(beside).getByRole('button', { name: m.tile_select() }))
    }
    fireEvent.contextMenu(await tile('a'))
    expect(await screen.findByRole('menuitem', { name: m.album_remove() })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: m.album_cover_choose() })).toBeNull()

    cleanup()
    album = shared
    renderApp(`/albums/${summer.id}`)
    fireEvent.contextMenu(await tile('a'))
    expect(await screen.findByRole('menuitem', { name: m.menu_open() })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: m.album_cover_choose() })).toBeNull()
  })

  it('lists the albums by name or by their newest photo, in the sidebar as well', async () => {
    const zoo = albumOf({
      ...empty,
      id: '01890a5d-ac96-774b-bcce-b302099a8102',
      name: 'Zoo',
      newestLocal: '2026-02-01T00:00:00',
    })
    albumsApi({ 'GET /api/albums': () => json(200, [summer, zoo, empty]) })
    const { user } = renderApp('/albums')
    const names = [summer.name, zoo.name, empty.name]
    const listed = async (area: HTMLElement) =>
      within(area)
        .getAllByRole('link')
        .map((link) => names.find((name) => link.textContent.startsWith(name)))
        .filter((name) => name !== undefined)
    const main = await screen.findByRole('main')
    await waitFor(async () => expect(await listed(main)).toEqual(['Summer', 'Zoo', 'Empty']))

    await user.click(within(main).getByRole('button', { name: m.sort_label() }))
    await user.click(await screen.findByRole('menuitemradio', { name: m.sort_albums_name() }))
    await waitFor(async () => expect(await listed(main)).toEqual(['Empty', 'Summer', 'Zoo']))
    const sidebar = screen
      .getByRole('button', { name: m.nav_albums() })
      .closest<HTMLElement>('[data-slot="sidebar-group"]')
    expect(await listed(sidebar ?? document.body)).toEqual(['Empty', 'Summer', 'Zoo'])

    await user.click(within(main).getByRole('button', { name: m.sort_label() }))
    await user.click(await screen.findByRole('menuitemradio', { name: m.sort_albums_newest() }))
    await waitFor(async () => expect((await listed(main))[0]).toBe('Zoo'))
  })

  it('stays on an asset archived from the album, and moves on from one trashed', async () => {
    const calls = albumsApi(
      Object.fromEntries(entries.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    )
    const { router, user } = renderApp(`/albums/${summer.id}/c`)
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_previous() }).hasAttribute('disabled')).toBe(false),
    )

    await user.click(await screen.findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.action_archive() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(router.state.location.pathname).toBe(`/albums/${summer.id}/c`)

    await user.keyboard('{Delete}')
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}/b`))
    expect(commandsIn(calls)).toEqual([
      { type: 'setArchived', assetIds: ['c'], archived: true },
      { type: 'trash', assetIds: ['c'] },
    ])
  })

  it('says so when it is empty, and when it is gone', async () => {
    albumsApi({ [`GET /api/albums/gone/assets?offset=0&limit=200`]: () => apiError(404, 'album_not_found') })
    const { router } = renderApp(`/albums/${empty.id}`)
    expect(await screen.findByText(m.album_empty_title())).toBeTruthy()

    await router.navigate({ to: '/albums/$albumId', params: { albumId: 'gone' } })
    expect(await screen.findByText(m.album_not_found_title())).toBeTruthy()
  })
})
