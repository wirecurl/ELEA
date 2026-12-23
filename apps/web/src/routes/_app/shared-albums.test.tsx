import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ASSETS_TYPE } from '@/lib/asset-drag'
import { m } from '@/paraglide/messages'
import { albumOf, ownItem, sharedItem } from '@/test/albums'
import { applied, commandsIn, json, mockApi } from '@/test/api'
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

type Handlers = Parameters<typeof mockApi>[0]

function albumsApi(handlers: Handlers = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/albums': () => json(200, [mine, bens]),
    [`GET /api/albums/${mine.id}/assets`]: () => json(200, { items: [ownItem(summary(own))], hasMore: false }),
    [`GET /api/albums/${bens.id}/assets`]: () =>
      json(200, { items: [ownItem(summary(own)), sharedItem('x', ben)], hasMore: false }),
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
    expect(screen.getAllByRole('img', { name: m.album_shared_by({ name: ben.name }) })).toHaveLength(1)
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
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${bens.id}/a`))
    expect(await screen.findByRole('button', { name: m.action_trash() })).toBeTruthy()
    expect(calls.filter(({ path }) => path.startsWith('/api/assets/')).map(({ path }) => path)).toEqual([
      '/api/assets/a',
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
