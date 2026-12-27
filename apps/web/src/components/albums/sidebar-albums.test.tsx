import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { albumOf } from '@/test/albums'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { ben, personal } from '@/test/timeline'

const NEW_ID = '01890a5d-ac96-774b-bcce-b302099a8199'

vi.mock('@/lib/uuid', () => ({ uuidv7: () => '01890a5d-ac96-774b-bcce-b302099a8199' }))

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  localStorage.clear()
  document.cookie = 'sidebar_state=; path=/; max-age=0'
})

const summer = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8100',
  name: 'Summer at the lake with the whole family and the neighbours',
  assetCount: 3,
  coverAssetId: 'c',
  createdAt: '2026-02-01T00:00:00Z',
})
const empty = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8101',
  name: 'Empty',
  createdAt: '2026-01-01T00:00:00Z',
})

const nothingGone = { people: [], places: [], albums: [] }

type Handlers = Parameters<typeof mockApi>[0]

/** Signs in on the trash, a page that shows no albums itself, with `albums` in the sidebar. */
function signedIn(albums: Handlers[string] = () => json(200, [summer, empty]), handlers: Handlers = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/albums': albums,
    'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
    [`GET /api/albums/${summer.id}/assets?offset=0&limit=200`]: () => json(200, { items: [], hasMore: false }),
    [`GET /api/albums/${empty.id}/assets?offset=0&limit=200`]: () => json(200, { items: [], hasMore: false }),
    ...handlers,
  })
}

const trigger = () => screen.findByRole('button', { name: m.nav_albums() })

async function group(): Promise<HTMLElement> {
  const element = (await trigger()).closest<HTMLElement>('[data-slot="sidebar-group"]')
  if (!element) throw new Error('no albums group in the sidebar')
  return element
}

const albumLinks = async () => within(await group()).queryAllByRole('link')
const linkNames = async () => (await albumLinks()).map((link) => link.textContent)
const current = async () =>
  (await albumLinks()).filter((link) => link.getAttribute('aria-current') === 'page').map((link) => link.textContent)

describe('the albums in the sidebar', () => {
  it('lists every album in the order of the albums page, each with its cover, leading to its page', async () => {
    signedIn()
    const { router, user } = renderApp('/trash')

    await waitFor(async () => expect(await linkNames()).toEqual([summer.name, empty.name]))
    const [first, second] = await albumLinks()
    expect(first?.getAttribute('href')).toBe(`/albums/${summer.id}`)
    expect(first?.querySelector('img')?.getAttribute('src')).toBe('/api/assets/c/thumbnail')
    expect(second?.querySelector('img')).toBeNull()
    expect(second?.querySelector('svg')).toBeTruthy()

    if (!first) throw new Error('no link to the first album')
    await user.click(first)
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${summer.id}`))
  })

  it('marks the open album', async () => {
    signedIn()
    renderApp(`/albums/${summer.id}`)

    await waitFor(async () => expect(await current()).toEqual([summer.name]))
  })

  it('scrolls to the open album, and to another one opened elsewhere', async () => {
    const scrolled: (string | null)[] = []
    vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(function (this: Element) {
      scrolled.push(this.textContent)
    })
    signedIn()
    const { router } = renderApp(`/albums/${empty.id}`)
    await waitFor(() => expect(scrolled).toEqual([empty.name]))

    await act(() => router.navigate({ to: '/albums/$albumId', params: { albumId: summer.id } }))
    await waitFor(() => expect(scrolled).toEqual([empty.name, summer.name]))
  })

  it('lists nothing without albums', async () => {
    signedIn(() => json(200, []))
    renderApp('/trash')

    expect(await screen.findByRole('heading', { level: 1, name: m.nav_trash() })).toBeTruthy()
    await waitFor(async () => expect(await linkNames()).toEqual([]))
    expect(within(await group()).queryByRole('status')).toBeNull()
  })

  it('shows skeletons while loading', async () => {
    signedIn(() => new Promise<Response>(() => {}))
    renderApp('/trash')

    expect(await within(await group()).findByRole('status', { name: m.ui_loading() })).toBeTruthy()
    expect(await linkNames()).toEqual([])
  })

  it('says so quietly when the albums cannot be loaded, and tries again', async () => {
    let refused = true
    signedIn(() => (refused ? apiError(403, 'forbidden') : json(200, [empty])))
    const { user } = renderApp('/trash')

    const sidebar = await group()
    expect(await within(sidebar).findByText(m.nav_albums_failed())).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()

    refused = false
    await user.click(within(sidebar).getByRole('button', { name: m.error_retry() }))

    await waitFor(async () => expect(await linkNames()).toEqual([empty.name]))
    expect(within(sidebar).queryByText(m.nav_albums_failed())).toBeNull()
  })

  it('folds the albums away and keeps them folded across reloads', async () => {
    signedIn()
    const { user } = renderApp('/trash')
    await waitFor(async () => expect(await linkNames()).toHaveLength(2))
    expect((await trigger()).getAttribute('aria-expanded')).toBe('true')

    await user.click(await trigger())

    expect((await trigger()).getAttribute('aria-expanded')).toBe('false')
    await waitFor(async () => expect(await linkNames()).toEqual([]))

    cleanup()
    signedIn()
    const reloaded = renderApp('/trash')
    expect((await trigger()).getAttribute('aria-expanded')).toBe('false')
    expect(await linkNames()).toEqual([])

    ;(await trigger()).focus()
    await reloaded.user.keyboard('{Enter}')
    await waitFor(async () => expect(await linkNames()).toHaveLength(2))
    expect(localStorage.length).toBe(0)
  })

  it('drops an album deleted on the albums page without a reload', async () => {
    let albums = [summer, empty]
    const calls = signedIn(() => json(200, albums), { 'POST /api/commands': applied })
    const { user } = renderApp('/albums')
    await waitFor(async () => expect(await linkNames()).toEqual([summer.name, empty.name]))

    const card = (await within(await screen.findByRole('main')).findByText(empty.name)).closest('li')
    if (!card) throw new Error('no card for the empty album')
    await user.click(within(card).getByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_delete() }))
    albums = [summer]
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.album_delete() }))

    await waitFor(async () => expect(await linkNames()).toEqual([summer.name]))
    expect(commandsIn(calls)).toEqual([{ type: 'deleteAlbum', albumId: empty.id }])
  })

  it('deletes the open album from its context menu once confirmed, and leaves for the albums page', async () => {
    let albums = [summer, empty]
    const calls = signedIn(() => json(200, albums), { 'POST /api/commands': applied })
    const { router, user } = renderApp(`/albums/${empty.id}`)
    await waitFor(async () => expect(await linkNames()).toEqual([summer.name, empty.name]))
    const link = (await albumLinks())[1]
    if (!link) throw new Error('no link to the empty album')

    link.focus()
    await user.keyboard('{ContextMenu}')
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_delete() }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([])

    await user.pointer({ keys: '[MouseRight]', target: link })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_delete() }))
    albums = [summer]
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.album_delete() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/albums'))
    expect(commandsIn(calls)).toEqual([{ type: 'deleteAlbum', albumId: empty.id }])
  })

  it.each([
    ['the heading of the albums', trigger],
    ['the entry of the library', () => screen.findByRole('link', { name: m.nav_albums() })],
  ])('makes a new album from the context menu of %s and goes there', async (_, find) => {
    const calls = signedIn(() => json(200, [summer]), {
      'POST /api/commands': applied,
      [`GET /api/albums/${NEW_ID}/assets?offset=0&limit=200`]: () => json(200, { assets: [], hasMore: false }),
    })
    const { router, user } = renderApp('/trash')

    await user.pointer({ keys: '[MouseRight]', target: await find() })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_new() }))
    const dialog = await screen.findByRole('dialog', { name: m.album_new() })
    await user.type(within(dialog).getByRole('textbox'), 'Empty{Enter}')

    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${NEW_ID}`))
    expect(commandsIn(calls)).toEqual([{ type: 'createAlbum', albumId: NEW_ID, name: 'Empty' }])
  })

  it('offers an album that fills itself there too', async () => {
    signedIn(() => json(200, [summer]), {
      'GET /api/people?scope=all': () => json(200, { people: [] }),
      'GET /api/places?scope=all': () => json(200, []),
      'GET /api/cameras?scope=all': () => json(200, []),
      'GET /api/keywords?scope=all': () => json(200, []),
      'GET /api/users': () => json(200, []),
    })
    const { user } = renderApp('/trash')

    await user.pointer({ keys: '[MouseRight]', target: await trigger() })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_smart_new() }))

    expect(await screen.findByRole('dialog', { name: m.smart_new() })).toBeTruthy()
  })

  it('leads from the marks of an album to what fills it and to who shares it', async () => {
    const both = { ...summer, smart: true, memberCount: 2 }
    signedIn(() => json(200, [both, empty]), {
      'GET /api/people?scope=all': () => json(200, { enabled: true, people: [], suggestionCount: 0 }),
      'GET /api/places?scope=all': () => json(200, []),
      'GET /api/cameras?scope=all': () => json(200, []),
      'GET /api/keywords?scope=all': () => json(200, []),
      'GET /api/users': () => json(200, []),
      'POST /api/albums/preview': () => json(200, { assetCount: 0, assets: [], gone: nothingGone }),
      [`GET /api/albums/${both.id}/criteria`]: () =>
        json(200, { rule: { version: 1, scope: 'all', favourites: true }, gone: nothingGone }),
      [`GET /api/albums/${both.id}/sharing`]: () =>
        json(200, { owner: { id: me.id, name: me.name }, members: [], allowDownloads: false }),
    })
    const { router, user } = renderApp('/trash')
    const sidebar = await group()

    await user.click(await within(sidebar).findByRole('button', { name: m.smart_album() }))
    expect(await screen.findByRole('dialog', { name: m.smart_edit_title({ album: both.name }) })).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    await user.click(within(sidebar).getByRole('button', { name: m.album_shared_with({ count: 2, shown: '2' }) }))
    expect(await screen.findByRole('dialog', { name: m.sharing_title({ album: both.name }) })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/trash')
  })

  it('only marks a smart album of somebody else, but tells who shares it', async () => {
    const foreign = { ...summer, smart: true, role: 'viewer' as const, owner: ben, memberCount: 1 }
    signedIn(() => json(200, [foreign]), {
      'GET /api/users': () => json(200, []),
      [`GET /api/albums/${foreign.id}/sharing`]: () => json(200, { owner: ben, members: [], allowDownloads: false }),
    })
    const { user } = renderApp('/trash')
    const sidebar = await group()

    expect(await within(sidebar).findByRole('img', { name: m.smart_album() })).toBeTruthy()
    expect(within(sidebar).queryByRole('button', { name: m.smart_album() })).toBeNull()
    await user.click(within(sidebar).getByRole('button', { name: m.album_shared_by({ name: ben.name }) }))
    expect(await screen.findByRole('dialog', { name: m.sharing_members_title({ album: foreign.name }) })).toBeTruthy()
  })

  it('shows an album another device created without a reload', async () => {
    let albums = [summer]
    signedIn(() => json(200, albums))
    renderApp('/trash')
    await waitFor(async () => expect(await linkNames()).toEqual([summer.name]))

    act(() => FakeEventSource.opened[0]?.change(1))
    albums = [empty, summer]
    act(() => FakeEventSource.opened[0]?.change(2))

    await waitFor(async () => expect(await linkNames()).toEqual([empty.name, summer.name]))
  })

  it('closes the sheet on a phone once an album is chosen', async () => {
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === '(max-width: 767px)',
      addEventListener: () => {},
      removeEventListener: () => {},
    }))
    signedIn()
    const { router, user } = renderApp('/trash')

    await user.click(await screen.findByRole('button', { name: m.ui_sidebar_toggle() }))
    const sheet = await screen.findByRole('dialog')
    await user.click(await within(sheet).findByRole('link', { name: empty.name }))

    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${empty.id}`))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })
})
