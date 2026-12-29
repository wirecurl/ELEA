import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { AlbumSharing } from '@/lib/api/schema.gen'
import { ASSETS_TYPE } from '@/lib/asset-drag'
import { m } from '@/paraglide/messages'
import { albumOf, ownItem, sharedItem } from '@/test/albums'
import { type ApiCall, apiError, applied, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { ben, detail, entry, personal, summary, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const cleo = { id: '01890a5d-ac96-774b-bcce-b302099a8061', name: 'Cleo' }
const mine = albumOf({ id: '01890a5d-ac96-774b-bcce-b302099a8100', name: 'Mine', memberCount: 1 })
const bens = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8101',
  name: 'From Ben',
  assetCount: 2,
  coverAssetId: 'x',
  coverThumbhash: 'AAAA',
  coverInLibrary: false,
  owner: ben,
  role: 'contributor',
  memberCount: 1,
})
const looked = { ...bens, role: 'viewer' as const }
const own = entry('a', '2024-05')
const sharing: AlbumSharing = {
  owner: { id: me.id, name: me.name },
  members: [{ user: ben, role: 'viewer', addedAt: '2026-12-01T10:00:00Z', assetCount: 2 }],
  allowDownloads: false,
}

type Handlers = Parameters<typeof mockApi>[0]

function albumsApi(handlers: Handlers = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/albums': () => json(200, [mine, bens]),
    'GET /api/users': () => json(200, [{ id: me.id, name: me.name }, ben, cleo]),
    [`GET /api/albums/${mine.id}/assets`]: () => json(200, { items: [ownItem(summary(own))], hasMore: false }),
    [`GET /api/albums/${bens.id}/assets`]: () =>
      json(200, { items: [ownItem(summary(own)), sharedItem('x', ben)], hasMore: false }),
    [`GET /api/albums/${mine.id}/sharing`]: () => json(200, sharing),
    [`GET /api/albums/${bens.id}/sharing`]: () =>
      json(200, { ...sharing, owner: ben, members: [{ ...sharing.members[0], user: cleo, role: 'contributor' }] }),
    'GET /api/assets/a': () => json(200, detail(own)),
    'POST /api/commands': applied,
    ...handlers,
  })
}

const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject())
const card = async (name: string) =>
  (await within(await screen.findByRole('main')).findByText(name)).closest('li') ?? document.body
const pick = async (user: ReturnType<typeof renderApp>['user'], id: string) =>
  user.click(within((await tile(id)).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
const toolbar = () => screen.findByRole('toolbar', { name: m.selection_label() })
const changes = (calls: ApiCall[]) => calls.filter(({ method, path }) => method !== 'GET' && path.includes('/albums/'))

describe('shared albums', () => {
  it('says whose an album is and with how many people one is shared, and gets a foreign cover from the album', async () => {
    albumsApi()
    renderApp('/albums')

    const first = await card(bens.name)
    expect(within(first).getByText(m.album_shared_by({ name: ben.name }))).toBeTruthy()
    expect(first.querySelector('img')?.getAttribute('src')).toBe(
      `/api/albums/${bens.id}/assets/x/thumbnail?v=${encodeURIComponent('AAAA')}`,
    )
    expect(within(await card(mine.name)).getByText(m.album_shared_with({ count: 1, shown: '1' }))).toBeTruthy()
    expect(screen.getAllByRole('button', { name: m.album_shared_by({ name: ben.name }) })).toHaveLength(1)
  })

  it('offers somebody else’s album only to be left', async () => {
    let left = false
    const calls = albumsApi({
      'GET /api/albums': () => json(200, left ? [mine] : [mine, bens]),
      [`DELETE /api/albums/${bens.id}/members/${me.id}`]: () => {
        left = true
        return empty()
      },
    })
    const { router, user } = renderApp(`/albums/${bens.id}`)

    await screen.findByRole('heading', { level: 2, name: bens.name })
    expect(screen.queryByRole('button', { name: m.album_share() })).toBeNull()
    await user.click(screen.getByRole('button', { name: m.album_actions() }))
    expect((await screen.findAllByRole('menuitem')).map((entry) => entry.textContent)).toEqual([
      m.pin_add(),
      m.album_members_show(),
      m.menu_album_leave(),
    ])
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_leave() }))
    const confirm = await screen.findByRole('alertdialog')
    expect(within(confirm).getByText(m.album_leave_description())).toBeTruthy()
    expect(changes(calls)).toEqual([])
    await user.click(within(confirm).getByRole('button', { name: m.album_leave() }))

    expect(await screen.findByText(m.album_left())).toBeTruthy()
    await waitFor(() => expect(router.state.location.pathname).toBe('/albums'))
    expect(changes(calls)).toHaveLength(1)
  })

  it('lets a member take out only what they added, and drag only what is in their library', async () => {
    const calls = albumsApi()
    const { user } = renderApp(`/albums/${bens.id}`)

    const foreign = await tile('x')
    expect(foreign.querySelector('img')?.getAttribute('src')).toBe(`/api/albums/${bens.id}/assets/x/thumbnail`)
    expect((await tile('a')).querySelector('img')?.getAttribute('src')).toBe('/api/assets/a/thumbnail')
    expect(fireEvent.dragStart(foreign, { dataTransfer: new DataTransfer() })).toBe(false)

    await pick(user, 'x')
    const remove = within(await toolbar()).getByRole('button', { name: m.album_remove() })
    expect(remove.getAttribute('aria-disabled')).toBe('true')
    expect(remove.getAttribute('aria-description')).toBe(m.error_album_entry_forbidden())
    expect(within(await toolbar()).queryByRole('button', { name: m.action_download() })).toBeNull()
    expect(within(await toolbar()).queryByRole('button', { name: m.action_favourite() })).toBeNull()

    const transfer = new DataTransfer()
    await pick(user, 'a')
    fireEvent.dragStart(await tile('a'), { dataTransfer: transfer })
    expect(transfer.getData(ASSETS_TYPE)).toBe('["a"]')

    await user.pointer({ keys: '[MouseRight]', target: foreign })
    expect(await screen.findByRole('menuitem', { name: m.menu_open() })).toBeTruthy()
    for (const name of [m.album_remove(), m.action_favourite(), m.menu_trash(), m.action_download()]) {
      expect(screen.queryByRole('menuitem', { name })).toBeNull()
    }
    expect(commandsIn(calls)).toEqual([])
  })

  it('downloads what is somebody else’s as a single file', async () => {
    albumsApi({
      [`GET /api/albums/${bens.id}/assets`]: () =>
        json(200, { items: [sharedItem('x', ben, { canDownload: true })], hasMore: false }),
    })
    const { user } = renderApp(`/albums/${bens.id}`)

    await user.pointer({ keys: '[MouseRight]', target: await tile('x') })
    const download = await screen.findByRole('menuitem', { name: m.viewer_download_menu() })
    expect(download.getAttribute('href')).toBe(`/api/albums/${bens.id}/assets/x/original`)
  })

  it('waits for the part of a video that its owner has just trimmed', async () => {
    const saved: string[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      saved.push(this.getAttribute('href') ?? '')
    })
    const original = `/api/albums/${bens.id}/assets/x/original`
    const answers = [apiError(404, 'not_ready')]
    const item = sharedItem('x', ben, { canDownload: true })
    if (item.asset.source !== 'album') throw new Error('not somebody else’s')
    item.asset.picture.kind = 'video'
    const calls = albumsApi({
      [`GET /api/albums/${bens.id}/assets`]: () => json(200, { items: [item], hasMore: false }),
      [`GET ${original}`]: () => answers.shift() ?? new Response('x', { status: 206 }),
    })
    const { user } = renderApp(`/albums/${bens.id}`)
    await user.pointer({ keys: '[MouseRight]', target: await tile('x') })
    fireEvent.click(await screen.findByRole('menuitem', { name: m.viewer_download_menu() }))
    await waitFor(() => expect(saved).toEqual([original]), { timeout: 2_000 })

    await user.keyboard('{Escape}')
    await user.dblClick(await tile('x'))
    const link = await within(await screen.findByRole('dialog')).findByRole('link', { name: m.viewer_download() })
    fireEvent.click(link)
    await waitFor(() => expect(saved).toEqual([original, original]))
    expect(calls.filter(({ path }) => path === original)).toHaveLength(3)
  })

  it('offers no key for what a photo seen through the album alone has no entry for', async () => {
    const calls = albumsApi({
      [`GET /api/albums/${bens.id}/assets`]: () =>
        json(200, {
          items: [ownItem(summary(own)), sharedItem('x', ben, { canDownload: true, canRemove: true })],
          hasMore: false,
        }),
    })
    const { user } = renderApp(`/albums/${bens.id}`)
    const foreign = await tile('x')

    act(() => foreign.focus())
    await user.keyboard('ferRcvtl{Delete}')
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.queryByRole('alertdialog')).toBeNull()
    expect(screen.queryByText(m.stars_not_own())).toBeNull()
    await user.keyboard('4')
    expect(await screen.findByText(m.stars_not_own())).toBeTruthy()
    await user.pointer({ keys: '[MouseRight]', target: foreign })
    const entries = await screen.findAllByRole('menuitem')
    expect(entries.map((entry) => entry.textContent)).toEqual([
      m.menu_open(),
      `${m.slideshow()}S`,
      m.album_remove(),
      m.viewer_download_menu(),
    ])
    await user.keyboard('{Escape}')

    await pick(user, 'a')
    await pick(user, 'x')
    await user.keyboard('fcv{Delete}')
    expect(screen.queryByRole('alertdialog')).toBeNull()
    expect(commandsIn(calls)).toEqual([])
    await user.click(within(await toolbar()).getByRole('button', { name: m.album_remove() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toEqual({ type: 'removeFromAlbum', albumId: bens.id, assetIds: ['a', 'x'] })
  })

  it('says that a selection with somebody else’s gets no stars', async () => {
    const calls = albumsApi({
      [`GET /api/albums/${bens.id}/assets`]: () =>
        json(200, { items: [ownItem(summary(own)), sharedItem('x', ben, { canRemove: true })], hasMore: false }),
    })
    const { user } = renderApp(`/albums/${bens.id}`)
    await pick(user, 'a')
    await pick(user, 'x')
    await user.keyboard('4')
    expect(await screen.findByText(m.stars_not_own())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('takes a removal back from its toast', async () => {
    const calls = albumsApi()
    const { user } = renderApp(`/albums/${mine.id}`)

    await pick(user, 'a')
    await user.click(within(await toolbar()).getByRole('button', { name: m.album_remove() }))
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))

    expect(await screen.findByText(m.undo_done())).toBeTruthy()
    const [removal, undo] = commandsIn(calls)
    expect(removal).toEqual({ type: 'removeFromAlbum', albumId: mine.id, assetIds: ['a'] })
    expect(undo?.type).toBe('undoAlbumChange')
  })

  it('adds nothing to an album the user only looks at', async () => {
    albumsApi({
      'GET /api/albums': () => json(200, [mine, looked]),
      [`GET /api/albums/${bens.id}/assets`]: () => json(200, { items: [], hasMore: false }),
    })
    const { router, user } = renderApp(`/albums/${looked.id}`)
    expect(await screen.findByText(m.album_empty_shared())).toBeTruthy()

    await router.navigate({ to: '/albums/$albumId', params: { albumId: mine.id } })
    const transfer = new DataTransfer()
    fireEvent.pointerDown(await tile('a'), { pointerType: 'mouse' })
    fireEvent.dragStart(await tile('a'), { dataTransfer: transfer })
    const target = await screen.findByRole('link', { name: new RegExp(looked.name) })
    expect(fireEvent.dragOver(target, { dataTransfer: transfer })).toBe(true)

    await user.pointer({ keys: '[MouseRight]', target: await tile('a') })
    await user.hover(await screen.findByRole('menuitem', { name: m.action_add_to_album() }))
    expect(await screen.findByRole('menuitem', { name: mine.name })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: looked.name })).toBeNull()
  })

  it('shows what is somebody else’s in the reduced viewer, and the user’s own with all its actions', async () => {
    const calls = albumsApi({
      [`GET /api/albums/${bens.id}/assets`]: () =>
        json(200, { items: [ownItem(summary(own)), sharedItem('x', ben, { canDownload: true })], hasMore: false }),
    })
    const { router, user } = renderApp(`/albums/${bens.id}/x`)

    expect(await screen.findByText(m.album_added_by({ name: ben.name }))).toBeTruthy()
    const download = screen.getByRole('link', { name: m.viewer_download() })
    expect(download.getAttribute('href')).toBe(`/api/albums/${bens.id}/assets/x/original`)
    for (const name of [m.viewer_info(), m.action_trash(), m.action_favourite()]) {
      expect(screen.queryByRole('button', { name })).toBeNull()
    }
    await user.keyboard('0')
    expect(await screen.findByText(m.stars_not_own())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${bens.id}/a`))
    expect(await screen.findByRole('button', { name: m.action_trash() })).toBeTruthy()
    expect(calls.filter(({ path }) => path.startsWith('/api/assets/')).map(({ path }) => path)).toEqual([
      '/api/assets/a',
      '/api/assets/a/text?original=false',
    ])
  })

  it('looks for an opened photo on the later pages of a shared album', async () => {
    albumsApi({
      [`GET /api/albums/${bens.id}/assets?offset=0&limit=200`]: () =>
        json(200, { items: [ownItem(summary(own))], hasMore: true }),
      [`GET /api/albums/${bens.id}/assets?offset=200&limit=200`]: () =>
        json(200, { items: [sharedItem('x', ben)], hasMore: false }),
    })
    renderApp(`/albums/${bens.id}/x`)

    expect(await screen.findByText(m.album_added_by({ name: ben.name }))).toBeTruthy()
    expect(screen.queryByRole('link', { name: m.viewer_download() })).toBeNull()
  })
})

describe('sharing an album', () => {
  const open = async () => {
    const rendered = renderApp(`/albums/${mine.id}`)
    await rendered.user.click(await screen.findByRole('button', { name: m.album_actions() }))
    await rendered.user.click(await screen.findByRole('menuitem', { name: m.menu_album_members() }))
    return { ...rendered, dialog: await screen.findByRole('dialog') }
  }

  it('shares it with somebody who does not have it yet, in the role chosen', async () => {
    const added = { user: cleo, role: 'contributor', addedAt: '2026-12-02T10:00:00Z', assetCount: 0 } as const
    let current = sharing
    const calls = albumsApi({
      [`GET /api/albums/${mine.id}/sharing`]: () => json(200, current),
      [`PUT /api/albums/${mine.id}/members/${cleo.id}`]: () => {
        current = { ...sharing, members: [...sharing.members, added] }
        return json(200, current)
      },
    })
    const { user, dialog } = await open()

    await user.click(await within(dialog).findByRole('button', { name: m.sharing_add() }))
    expect(await within(dialog).findByText(m.sharing_add_missing())).toBeTruthy()
    await user.click(within(dialog).getByLabelText(m.sharing_add_label()))
    expect((await screen.findAllByRole('option')).map((option) => option.textContent)).toEqual([cleo.name])
    await user.click(await screen.findByRole('option', { name: cleo.name }))
    await user.click(within(dialog).getByRole('combobox', { name: m.sharing_role_new() }))
    await user.click(await screen.findByRole('option', { name: m.sharing_role_contributor() }))
    await user.click(within(dialog).getByRole('button', { name: m.sharing_add() }))

    expect(await screen.findByText(m.sharing_added({ album: mine.name, name: cleo.name }))).toBeTruthy()
    expect(await within(dialog).findByText(m.sharing_add_nobody())).toBeTruthy()
    expect(changes(calls).map(({ body }) => body)).toEqual([{ role: 'contributor' }])
  })

  it('changes a role and the downloads, and takes somebody out after saying what goes along', async () => {
    const calls = albumsApi({
      [`PUT /api/albums/${mine.id}/members/${ben.id}`]: () => json(200, sharing),
      [`PUT /api/albums/${mine.id}/sharing`]: () => json(200, { ...sharing, allowDownloads: true }),
      [`DELETE /api/albums/${mine.id}/members/${ben.id}`]: () => empty(),
    })
    const { user, dialog } = await open()

    const role = await within(dialog).findByRole('combobox', { name: m.sharing_role({ name: ben.name }) })
    expect(role.textContent).toContain(m.sharing_role_viewer())
    await user.click(role)
    await user.click(await screen.findByRole('option', { name: m.sharing_role_contributor() }))
    await waitFor(() => expect(changes(calls)).toHaveLength(1))
    await user.click(within(dialog).getByRole('switch', { name: m.sharing_downloads() }))
    await waitFor(() => expect(changes(calls)).toHaveLength(2))
    await user.click(within(dialog).getByRole('button', { name: m.sharing_remove_label({ name: ben.name }) }))
    const confirm = await screen.findByRole('alertdialog')
    expect(confirm.textContent).toContain(m.sharing_remove_contributed({ count: 2, shown: '2' }))
    await user.click(within(confirm).getByRole('button', { name: m.sharing_remove() }))

    expect(await screen.findByText(m.sharing_removed({ name: ben.name }))).toBeTruthy()
    expect(changes(calls).map(({ method, body }) => ({ method, body }))).toEqual([
      { method: 'PUT', body: { role: 'contributor' } },
      { method: 'PUT', body: { allowDownloads: true } },
      { method: 'DELETE', body: undefined },
    ])
  })

  it('says why sharing was refused and stays open', async () => {
    albumsApi({
      [`PUT /api/albums/${mine.id}/members/${cleo.id}`]: () => apiError(404, 'user_not_found'),
    })
    const { user, dialog } = await open()

    await user.click(await within(dialog).findByLabelText(m.sharing_add_label()))
    await user.click(await screen.findByRole('option', { name: cleo.name }))
    await user.click(within(dialog).getByRole('button', { name: m.sharing_add() }))

    expect(await screen.findByText(m.error_user_not_found())).toBeTruthy()
    expect(screen.getByRole('dialog')).toBeTruthy()
  })

  it('shows a member who is in it, without a way to change that', async () => {
    albumsApi()
    const { user } = renderApp(`/albums/${bens.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.album_members_show() }))

    const dialog = await screen.findByRole('dialog')
    const [owner, member] = await within(dialog).findAllByRole('listitem')
    expect(owner?.textContent).toBe(ben.name + m.sharing_owner())
    expect(member?.textContent).toContain(m.sharing_role_contributor())
    expect(within(dialog).getByText(m.sharing_downloads_off())).toBeTruthy()
    expect(within(dialog).queryByRole('switch')).toBeNull()
    expect(within(dialog).queryByRole('combobox')).toBeNull()
  })

  it('says in the links dialog that a link does not show what others added', async () => {
    albumsApi({ [`GET /api/albums/${mine.id}/links`]: () => json(200, []) })
    const { user } = renderApp(`/albums/${mine.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_share() }))
    expect((await screen.findByRole('dialog')).textContent).toContain(m.links_shared())
  })
})
