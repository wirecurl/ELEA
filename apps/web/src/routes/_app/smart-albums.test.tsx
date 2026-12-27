import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { AlbumCriteria, AlbumPreview, AlbumRule, AlbumSharing } from '@/lib/api/schema.gen'
import { ASSETS_TYPE } from '@/lib/asset-drag'
import { m } from '@/paraglide/messages'
import { albumOf, ownItem } from '@/test/albums'
import { type ApiCall, apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { person } from '@/test/people'
import { ben, detail, entry, personal, summary, withLayoutWidth } from '@/test/timeline'

const NEW_ID = '01890a5d-ac96-774b-bcce-b302099a8199'

vi.mock('@/lib/uuid', () => ({ uuidv7: () => '01890a5d-ac96-774b-bcce-b302099a8199' }))

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const emma = person(1, 'Emma', { id: 'emma' })
const paul = person(2, 'Paul', { id: 'paul' })
const album = albumOf({ id: '01890a5d-ac96-774b-bcce-b302099a8100', name: 'Emma 2026', assetCount: 1, smart: true })
const trip = albumOf({ id: '01890a5d-ac96-774b-bcce-b302099a8101', name: 'Trip' })
const own = entry('a', '2024-05')
const rule: AlbumRule = { version: 1, scope: 'all', people: ['emma'], time: { type: 'year', year: 2026 } }
const nothingGone = { people: [], places: [], albums: [] }
const sharing: AlbumSharing = { owner: { id: me.id, name: me.name }, members: [], allowDownloads: false }

type Handlers = Parameters<typeof mockApi>[0]

const criteria = (fields: Partial<AlbumCriteria> = {}) => json(200, { rule, gone: nothingGone, ...fields })
const matching = (assetCount: number): AlbumPreview => ({
  assetCount,
  assets: assetCount === 0 ? [] : [own],
  gone: nothingGone,
})

function smartApi(handlers: Handlers = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/albums': () => json(200, [album, trip, { ...album, id: NEW_ID, name: 'New' }]),
    [`GET /api/albums/${NEW_ID}/assets`]: () => json(200, { items: [], hasMore: false }),
    'GET /api/users': () => json(200, [{ id: me.id, name: me.name }, ben]),
    'GET /api/people?scope=all': () => json(200, { enabled: true, people: [emma, paul], suggestionCount: 0 }),
    'GET /api/places?scope=all': () => json(200, []),
    'GET /api/cameras?scope=all': () => json(200, [{ camera: { make: 'Apple', model: 'iPhone 15' }, assetCount: 3 }]),
    'GET /api/keywords?scope=all': () => json(200, [{ name: 'Strand', assetCount: 3 }]),
    'POST /api/albums/preview': () => json(200, matching(12)),
    'GET /api/assets/a': () => json(200, detail(own)),
    [`GET /api/albums/${album.id}/assets`]: () =>
      json(200, { items: [ownItem(summary(own), { canRemove: false })], hasMore: false }),
    [`GET /api/albums/${trip.id}/assets`]: () => json(200, { items: [ownItem(summary(own))], hasMore: false }),
    [`GET /api/albums/${album.id}/criteria`]: () => criteria(),
    [`GET /api/albums/${album.id}/sharing`]: () => json(200, sharing),
    [`GET /api/albums/${album.id}/links`]: () => json(200, []),
    'POST /api/commands': applied,
    ...handlers,
  })
}

const previews = (calls: ApiCall[]) =>
  calls.filter(({ path }) => path === '/api/albums/preview').map(({ body }) => (body as { rule: AlbumRule }).rule)
const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject())
type User = ReturnType<typeof renderApp>['user']

async function pick(user: User, dialog: HTMLElement, field: string, option: string) {
  await user.click(await within(dialog).findByLabelText(field))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('creating a smart album', () => {
  it('shows what matches while criteria are chosen, then creates it and opens it', async () => {
    const calls = smartApi()
    const { router, user } = renderApp('/albums')
    await user.click(await screen.findByRole('button', { name: m.albums_add() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_smart_new() }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(m.smart_preview_choose())).toBeTruthy()

    await user.type(within(dialog).getByLabelText(m.name()), 'Emma 2026')
    await pick(user, dialog, m.smart_people(), 'Emma')
    expect(await within(dialog).findByText(m.timeline_count({ count: 12, shown: '12' }))).toBeTruthy()
    expect(within(dialog).queryByRole('group', { name: m.smart_people_match() })).toBeNull()
    await user.keyboard('{Escape}')
    await pick(user, dialog, m.smart_time(), m.smart_time_year())
    const year = within(dialog).getByLabelText(m.date_year())
    await user.clear(year)
    expect(within(dialog).getByText(m.smart_year_invalid({ first: 1800, last: 9998 }))).toBeTruthy()
    await user.type(year, '2026')
    await user.click(within(dialog).getByRole('button', { name: m.album_create() }))

    await waitFor(() => expect(router.state.location.pathname).toBe(`/albums/${NEW_ID}`))
    expect(await screen.findByText(m.smart_empty_title())).toBeTruthy()
    const [created] = commandsIn(calls)
    expect(created).toMatchObject({
      type: 'createSmartAlbum',
      name: 'Emma 2026',
      rule: { version: 1, scope: 'all', people: ['emma'], time: { type: 'year', year: 2026 } },
    })
    expect(previews(calls).at(-1)).toMatchObject({ people: ['emma'], time: { type: 'year', year: 2026 } })
  })

  it('asks for a name and a criterion, and whether all or any of several people count', async () => {
    const calls = smartApi({ 'POST /api/albums/preview': () => json(200, matching(0)) })
    const { user } = renderApp('/albums')
    await user.click(await screen.findByRole('button', { name: m.albums_add() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_smart_new() }))
    const dialog = await screen.findByRole('dialog')

    await user.click(within(dialog).getByRole('button', { name: m.album_create() }))
    expect((await within(dialog).findAllByRole('alert')).map((alert) => alert.textContent)).toContain(
      m.smart_preview_choose(),
    )
    expect(within(dialog).getByLabelText(m.name()).getAttribute('aria-invalid')).toBe('true')
    await pick(user, dialog, m.smart_people(), 'Emma')
    await user.click(await screen.findByRole('option', { name: 'Paul' }))
    await user.keyboard('{Escape}')
    await user.click(await within(dialog).findByRole('button', { name: m.smart_people_any() }))

    expect(await within(dialog).findByText(m.smart_preview_none())).toBeTruthy()
    await waitFor(() => expect(previews(calls).at(-1)).toMatchObject({ people: ['emma', 'paul'], peopleMatch: 'any' }))
    expect(commandsIn(calls)).toEqual([])
  })

  it('starts from the filters of a search and says that the words stay behind', async () => {
    const calls = smartApi({
      'POST /api/search': () => json(200, { assets: [], total: 0 }),
      'GET /api/search/progress': () => json(200, {}),
    })
    const { user } = renderApp('/search?q=%22cake%22')
    await user.click(await screen.findByRole('button', { name: m.search_kind_video() }))
    await user.click(await screen.findByRole('button', { name: m.smart_save_search() }))

    const dialog = await screen.findByRole('dialog')
    expect(dialog.textContent).toContain(m.smart_search_words())
    expect(within(dialog).getByRole('button', { name: m.search_kind_video() }).getAttribute('aria-pressed')).toBe(
      'true',
    )
    await user.type(within(dialog).getByLabelText(m.name()), 'Videos')
    await user.click(within(dialog).getByRole('button', { name: m.album_create() }))

    expect(await screen.findByText(m.smart_empty_title())).toBeTruthy()
    expect(commandsIn(calls)[0]).toMatchObject({ type: 'createSmartAlbum', rule: { kind: 'video' } })
  })

  it('takes a collection among the further criteria, which open where one is chosen', async () => {
    const calls = smartApi({
      'POST /api/search': () => json(200, { assets: [], total: 0 }),
      'GET /api/search/progress': () => json(200, {}),
    })
    const { user } = renderApp('/search?q=%22cake%22&collection=screenshots')
    await user.click(await screen.findByRole('button', { name: m.smart_save_search() }))

    const dialog = await screen.findByRole('dialog')
    const collection = within(dialog).getByRole('combobox', { name: m.collection() })
    expect(collection.textContent).toContain(m.collection_screenshots())
    await user.click(collection)
    await user.click(await screen.findByRole('option', { name: m.collection_selfies() }))
    await user.type(within(dialog).getByLabelText(m.name()), 'Selfies')
    await user.click(within(dialog).getByRole('button', { name: m.album_create() }))

    await waitFor(() =>
      expect(commandsIn(calls)[0]).toMatchObject({
        type: 'createSmartAlbum',
        rule: { version: 2, collection: 'selfies' },
      }),
    )
  })

  it('takes over that photos have all keywords of a search, which can be loosened to any', async () => {
    const calls = smartApi({
      'POST /api/search': () => json(200, { assets: [], total: 0 }),
      'GET /api/search/progress': () => json(200, {}),
    })
    const { user } = renderApp('/search?keywords=%5B%22Zoo%22%2C%22Strand%22%5D&unrated=true')
    await user.click(await screen.findByRole('button', { name: m.smart_save_search() }))

    const dialog = await screen.findByRole('dialog')
    const match = within(dialog).getByRole('group', { name: m.keywords_match() })
    expect(within(match).getByRole('button', { name: m.keywords_all() }).getAttribute('aria-pressed')).toBe('true')
    expect(within(dialog).getByRole('button', { name: m.rating_none() }).getAttribute('aria-pressed')).toBe('true')
    await user.type(within(dialog).getByLabelText(m.name()), 'Zoo')
    await user.click(within(dialog).getByRole('button', { name: m.album_create() }))

    await waitFor(() =>
      expect(commandsIn(calls)[0]).toMatchObject({
        type: 'createSmartAlbum',
        rule: { version: 4, unrated: true, keywords: ['Zoo', 'Strand'], keywordsMatch: 'all' },
      }),
    )
  })

  it('does not offer to save a search without filters', async () => {
    smartApi({
      'POST /api/search': () => json(200, { assets: [], total: 0 }),
      'GET /api/search/progress': () => json(200, {}),
    })
    renderApp('/search?q=%22cake%22')
    await screen.findByText(m.search_empty_title())
    expect(screen.queryByRole('button', { name: m.smart_save_search() })).toBeNull()
  })
})

describe('a smart album', () => {
  it('is marked, takes nothing in by hand and gives nothing away', async () => {
    const calls = smartApi()
    const { router, user } = renderApp(`/albums/${album.id}`)
    const heading = (await screen.findByRole('heading', { level: 2, name: album.name })).parentElement ?? document.body
    expect(within(heading).getByRole('img', { name: m.smart_album() })).toBeTruthy()
    expect(await screen.findAllByRole('button', { name: m.smart_album() })).toHaveLength(2)

    await user.pointer({ keys: '[MouseRight]', target: await tile('a') })
    expect(await screen.findByRole('menuitem', { name: m.menu_open() })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: m.album_remove() })).toBeNull()
    await user.keyboard('{Escape}')
    await user.click(
      within((await tile('a')).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }),
    )
    const toolbar = await screen.findByRole('toolbar', { name: m.selection_label() })
    expect(within(toolbar).queryByRole('button', { name: m.album_remove() })).toBeNull()

    await router.navigate({ to: '/albums/$albumId', params: { albumId: trip.id } })
    const transfer = new DataTransfer()
    transfer.setData(ASSETS_TYPE, '["a"]')
    const target = await screen.findByRole('link', { name: new RegExp(album.name) })
    expect(fireEvent.dragOver(target, { dataTransfer: transfer })).toBe(true)
    expect(commandsIn(calls)).toEqual([])
  })

  it('says that it fills itself while nothing matches', async () => {
    smartApi({ [`GET /api/albums/${album.id}/assets`]: () => json(200, { items: [], hasMore: false }) })
    renderApp(`/albums/${album.id}`)
    expect(await screen.findByText(m.smart_empty_title())).toBeTruthy()
    expect(screen.getByText(m.smart_empty_description())).toBeTruthy()
  })

  it('has its criteria edited from its menu', async () => {
    const calls = smartApi()
    const { user } = renderApp(`/albums/${album.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    expect((await screen.findAllByRole('menuitem')).map((entry) => entry.textContent)).toEqual([
      m.pin_add(),
      m.menu_album_rename(),
      m.menu_album_criteria(),
      m.menu_album_members(),
      m.menu_album_delete(),
    ])
    await user.click(screen.getByRole('menuitem', { name: m.menu_album_criteria() }))
    const dialog = await screen.findByRole('dialog')

    expect((await within(dialog).findByLabelText<HTMLInputElement>(m.date_year())).value).toBe('2026')
    await user.click(await within(dialog).findByRole('button', { name: m.search_remove_filter({ filter: 'Emma' }) }))
    await user.click(within(dialog).getByRole('button', { name: m.search_favourites() }))
    await user.click(within(dialog).getByRole('button', { name: m.smart_more() }))
    await pick(user, dialog, m.smart_cameras(), 'Apple iPhone 15')
    await user.keyboard('{Escape}')
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    expect(await screen.findByText(m.smart_saved())).toBeTruthy()
    expect(commandsIn(calls)).toMatchObject([
      {
        type: 'setAlbumRule',
        albumId: album.id,
        acceptsFuturePhotos: false,
        rule: { people: [], favourites: true, cameras: [{ make: 'Apple', model: 'iPhone 15' }] },
      },
    ])
  })

  it('looks for stars and keywords, spelled as the criteria have them', async () => {
    const calls = smartApi({
      [`GET /api/albums/${album.id}/criteria`]: () =>
        criteria({ rule: { version: 3, scope: 'all', keywords: ['STRAND', 'Gone'] } }),
    })
    const { user } = renderApp(`/albums/${album.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_criteria() }))
    const dialog = await screen.findByRole('dialog')

    for (const name of ['STRAND', 'Gone']) {
      await within(dialog).findByRole('button', { name: m.search_remove_filter({ filter: name }) })
    }
    await user.click(within(dialog).getByRole('button', { name: m.search_remove_filter({ filter: 'Gone' }) }))
    const stars = within(dialog).getByRole('group', { name: m.smart_rating() })
    await user.click(within(stars).getByRole('button', { name: m.rating_stars({ count: 4 }) }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    expect(await screen.findByText(m.smart_saved())).toBeTruthy()
    expect(commandsIn(calls)).toMatchObject([
      { type: 'setAlbumRule', rule: { version: 3, rating: 4, keywords: ['STRAND'] } },
    ])
  })

  it('asks before others see what new criteria match', async () => {
    let asked = false
    const calls = smartApi({
      'POST /api/commands': (call) => {
        if (asked) return applied(call)
        asked = true
        return apiError(409, 'future_photos_not_accepted')
      },
    })
    const { user } = renderApp(`/albums/${album.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_criteria() }))
    await user.click(await screen.findByRole('button', { name: m.ui_save() }))

    const confirm = await screen.findByRole('alertdialog')
    expect(confirm.textContent).toContain(m.smart_confirm_rule())
    expect(screen.queryByText(m.error_future_photos_not_accepted())).toBeNull()
    await user.click(within(confirm).getByRole('button', { name: m.ui_save() }))

    expect(await screen.findByText(m.smart_saved())).toBeTruthy()
    expect(commandsIn(calls).map((command) => 'acceptsFuturePhotos' in command && command.acceptsFuturePhotos)).toEqual(
      [false, true],
    )
  })

  it('says that a criterion is gone, on its card and its page, and drops it in the form', async () => {
    smartApi({
      'GET /api/albums': () => json(200, [{ ...album, criteriaGone: true }]),
      [`GET /api/albums/${album.id}/criteria`]: () => criteria({ gone: { ...nothingGone, people: ['emma'] } }),
    })
    const { router, user } = renderApp('/albums')
    expect(await screen.findByText(m.smart_gone_mark())).toBeTruthy()

    await router.navigate({ to: '/albums/$albumId', params: { albumId: album.id } })
    const alert = (await screen.findByText(m.smart_gone_title())).closest<HTMLElement>('[role=alert]')
    await user.click(within(alert ?? document.body).getByRole('button', { name: m.smart_edit() }))
    const dialog = await screen.findByRole('dialog')
    expect(await within(dialog).findByText(m.smart_gone_edit())).toBeTruthy()
    expect(within(dialog).queryByText('Emma')).toBeNull()
  })
})

describe('sharing a smart album', () => {
  it('says that later photos go out too, before and once more while adding somebody', async () => {
    const calls = smartApi({
      [`PUT /api/albums/${album.id}/members/${ben.id}`]: () =>
        json(200, {
          ...sharing,
          members: [{ user: ben, role: 'viewer', addedAt: '2026-12-01T10:00:00Z', assetCount: 0 }],
        }),
    })
    const { user } = renderApp(`/albums/${album.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_members() }))
    const dialog = await screen.findByRole('dialog')
    expect(await within(dialog).findByText(m.smart_share_description())).toBeTruthy()
    expect(within(dialog).queryByRole('combobox', { name: m.sharing_role_new() })).toBeNull()

    await user.click(await within(dialog).findByLabelText(m.sharing_add_label()))
    await user.click(await screen.findByRole('option', { name: ben.name }))
    await user.click(within(dialog).getByRole('button', { name: m.sharing_add() }))
    const confirm = await screen.findByRole('alertdialog')
    expect(confirm.textContent).toContain(m.smart_confirm_member({ name: ben.name }))
    expect(calls.filter(({ method }) => method === 'PUT')).toEqual([])
    await user.click(within(confirm).getByRole('button', { name: m.sharing_add() }))

    expect(await screen.findByText(m.sharing_added({ album: album.name, name: ben.name }))).toBeTruthy()
    expect(calls.filter(({ method }) => method === 'PUT').map(({ body }) => body)).toEqual([
      { role: 'viewer', acceptsFuturePhotos: true },
    ])
    expect(within(dialog).queryByRole('combobox', { name: m.sharing_role({ name: ben.name }) })).toBeNull()
  })

  it('creates a link only after the same question', async () => {
    const calls = smartApi({
      [`POST /api/albums/${album.id}/links`]: () => apiError(409, 'future_photos_not_accepted'),
    })
    const { user } = renderApp(`/albums/${album.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_share() }))
    const [plus] = await screen.findAllByRole('button', { name: m.link_new() })
    await user.click(plus ?? document.body)
    await user.click(await screen.findByRole('button', { name: m.link_create() }))
    const confirm = await screen.findByRole('alertdialog')
    expect(confirm.textContent).toContain(m.smart_confirm_link())
    await user.click(within(confirm).getByRole('button', { name: m.link_create() }))

    expect(await screen.findByText(m.error_future_photos_not_accepted())).toBeTruthy()
    const [sent, ...rest] = calls.filter(({ path, method }) => method === 'POST' && path.endsWith('/links'))
    expect(sent?.body).toMatchObject({ acceptsFuturePhotos: true })
    expect(rest).toEqual([])
  })

  it('is not offered when the criteria leave somebody out', async () => {
    smartApi({
      [`GET /api/albums/${album.id}/criteria`]: () => criteria({ rule: { ...rule, withoutPeople: ['paul'] } }),
    })
    const { user } = renderApp(`/albums/${album.id}`)
    await user.click(await screen.findByRole('button', { name: m.album_actions() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_members() }))
    expect(await screen.findByText(m.smart_blocked_description())).toBeTruthy()
    expect(screen.queryByLabelText(m.sharing_add_label())).toBeNull()
    await user.keyboard('{Escape}')

    await user.click(await screen.findByRole('button', { name: m.album_share() }))
    expect(await screen.findByText(m.smart_blocked_description())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.link_new() })).toBeNull()
  })
})
