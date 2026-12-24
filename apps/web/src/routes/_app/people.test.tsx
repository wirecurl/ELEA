import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { PeopleList, PeopleSuggestions, PersonSummary } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, applied, type ApiCall, commandOf, commandsIn, json, mockApi } from '@/test/api'
import { chooseLibrary, libraryFilter, me, renderApp, shellApi } from '@/test/app'
import { faceId, person, personId } from '@/test/people'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const anna = person(1, 'Anna')
const ben = person(12, 'Ben')
const nobody = person(7, null)
const hidden = person(3, 'Waiter', { hidden: true })
const everybody = [anna, ben, nobody, hidden]
const list = (people: PersonSummary[], extra: Partial<PeopleList> = {}): PeopleList => ({
  enabled: true,
  people,
  suggestionCount: 0,
  ...extra,
})
const stacked = entry('c', '2024-05', 3, { stack: { id: 'burst', size: 2 } })
const shown = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]

function peopleApi(overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/people?scope=all': () => json(200, list(everybody)),
    ...Object.fromEntries(everybody.map((one) => [`GET /api/people/${one.id}`, () => json(200, one)])),
    [`GET /api/timeline/buckets?scope=all&person=${ben.id}`]: () =>
      json(200, [bucket('2024-06', 2), bucket('2024-05', 1)]),
    [`GET /api/timeline?scope=all&person=${ben.id}&month=2024-06&offset=0&limit=2000`]: () => json(200, shown),
    [`GET /api/timeline?scope=all&person=${ben.id}&month=2024-05&offset=0&limit=2000`]: () => json(200, [stacked]),
    [`GET /api/timeline/stacks/burst?scope=all&person=${ben.id}`]: () =>
      json(200, { id: 'burst', kind: 'burst', keyAssetId: 'c', assets: [stacked, entry('d', '2024-05', 3)] }),
    'GET /api/assets/a': () => json(200, detail(entry('a', '2024-06', 20))),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const card = async (one: PersonSummary) => {
  const link = await waitFor(() => {
    const found = document.querySelector(`main a[href^="/people/${one.id}"]`)
    if (!found) throw new Error(`${one.name} is not on the page`)
    return found
  })
  return link.closest('li') ?? document.body
}
const act = async (user: ReturnType<typeof renderApp>['user'], one: PersonSummary, action: string) => {
  const name = m.person_actions({ name: one.name ?? m.person_unnamed() })
  await user.click(within(await card(one)).getByRole('button', { name }))
  await user.click(await screen.findByRole('menuitem', { name: action }))
}
const dialog = (name: string) => screen.findByRole('dialog', { name })
const undo = async (user: ReturnType<typeof renderApp>['user']) =>
  user.click(await screen.findByRole('button', { name: m.action_undo() }))
const lastId = (calls: ApiCall[]) => commandOf(calls.findLast((call) => call.path === '/api/commands')).id
const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body

describe('people', () => {
  it('lists those with a name, then the others, and hidden ones only when asked', async () => {
    peopleApi()
    const { user } = renderApp('/people')

    const named = await screen.findByRole('region', { name: m.people_named() })
    expect(
      within(named)
        .getAllByRole('link')
        .map((link) => link.textContent),
    ).toEqual([`Anna${m.person_photos({ count: 1, shown: '1' })}`, `Ben${m.person_photos({ count: 12, shown: '12' })}`])
    expect(within(named).getAllByRole('link')[0]?.querySelector('img')?.getAttribute('src')).toBe(
      `/api/faces/${faceId(1)}/thumbnail`,
    )
    const unnamed = screen.getByRole('region', { name: m.people_unnamed() })
    expect(within(unnamed).getByRole('link', { name: new RegExp(m.person_unnamed()) })).toBeTruthy()
    expect(screen.queryByText('Waiter')).toBeNull()

    await user.click(screen.getByRole('button', { name: m.people_show_hidden() }))
    expect(within(screen.getByRole('region', { name: m.people_hidden() })).getByText('Waiter')).toBeTruthy()
  })

  it('shows two hundred groups in portions', async () => {
    const crowd = Array.from({ length: 200 }, (_, index) => person(index + 100, null))
    peopleApi({ 'GET /api/people?scope=all': () => json(200, list(crowd)) })
    const { user } = renderApp('/people')

    const links = async () =>
      within(await screen.findByRole('region', { name: m.people_unnamed() })).getAllByRole('link')
    expect(await links()).toHaveLength(60)
    for (const count of [120, 180, 200]) {
      await user.click(screen.getByRole('button', { name: m.ui_show_more() }))
      expect(await links()).toHaveLength(count)
    }
    expect(screen.queryByRole('button', { name: m.ui_show_more() })).toBeNull()
  })

  it('says that faces are not looked for, and shows an admin where to turn it on', async () => {
    peopleApi({
      'GET /api/me': () => json(200, { ...me, isAdmin: true }),
      'GET /api/people?scope=all': () => json(200, list([], { enabled: false })),
    })
    renderApp('/people')

    expect(await screen.findByText(m.people_disabled_title())).toBeTruthy()
    const settings = await screen.findByRole('button', { name: m.people_open_settings() })
    expect(settings.getAttribute('href')).toBe('/admin/faces')
  })

  it('says when nobody was found yet', async () => {
    peopleApi({ 'GET /api/people?scope=all': () => json(200, list([])) })
    renderApp('/people')

    expect(await screen.findByText(m.people_empty_title())).toBeTruthy()
  })

  it('tells the people of the shared library apart and shows those of one library', async () => {
    const ours = person(5, 'Carla', { libraryId: shared.id })
    peopleApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/people?scope=all': () => json(200, list([anna, ours])),
      'GET /api/people?scope=shared': () => json(200, list([ours])),
    })
    const { router, user } = renderApp('/people')

    expect(within(await card(ours)).getByText(m.scope_shared())).toBeTruthy()
    expect(within(await card(anna)).queryByText(m.scope_shared())).toBeNull()
    expect(libraryFilter(m.library_both())).toBeNull()
    void router.navigate({ to: '/people', search: { scope: 'shared' } })
    await waitFor(() => expect(screen.queryByText('Anna')).toBeNull())
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    expect(within(await card(ours)).queryByText(m.scope_shared())).toBeNull()
    await chooseLibrary(user, m.library_shared(), m.library_both())
    expect(await screen.findByText('Anna')).toBeTruthy()
    await waitFor(() => expect(libraryFilter(m.library_both())).toBeNull())
  })

  it('names somebody, and takes the name back', async () => {
    const calls = peopleApi()
    const { user } = renderApp('/people')

    await act(user, nobody, m.person_add_name())
    await user.type(within(await dialog(m.person_name_title())).getByRole('combobox'), '  Carla {Enter}')

    expect(await screen.findByText(m.person_named({ name: 'Carla' }))).toBeTruthy()
    await undo(user)
    expect(await screen.findByText(m.undo_done())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      { type: 'renamePerson', personId: nobody.id, name: 'Carla' },
      { type: 'renamePerson', personId: nobody.id, name: null },
    ])
  })

  it('asks for a name before it saves one', async () => {
    const calls = peopleApi()
    const { user } = renderApp('/people')

    await act(user, nobody, m.person_add_name())
    await user.click(within(await dialog(m.person_name_title())).getByRole('button', { name: m.ui_save() }))
    expect(await screen.findByText(m.name_missing())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('never makes two people one because of a name, but asks', async () => {
    const calls = peopleApi()
    const { user } = renderApp('/people')

    await act(user, nobody, m.person_add_name())
    await user.type(within(await dialog(m.person_name_title())).getByRole('combobox'), 'anna{Enter}')
    const question = await dialog(m.person_same_title({ name: 'Anna' }))
    expect(commandsIn(calls)).toEqual([])
    await user.click(within(question).getByRole('button', { name: m.person_same_no() }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([{ type: 'renamePerson', personId: nobody.id, name: 'anna' }]),
    )
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    await act(user, nobody, m.person_add_name())
    await user.type(within(await dialog(m.person_name_title())).getByRole('combobox'), 'Anna{Enter}')
    await user.click(
      within(await dialog(m.person_same_title({ name: 'Anna' }))).getByRole('button', { name: m.person_same_yes() }),
    )
    expect(await screen.findByText(m.person_merged({ name: 'Anna' }))).toBeTruthy()
    const merge = lastId(calls)
    await user.click(screen.getAllByRole('button', { name: m.action_undo() })[0] ?? document.body)
    await waitFor(() =>
      expect(commandsIn(calls).slice(1)).toEqual([
        { type: 'mergePeople', personId: anna.id, otherIds: [nobody.id] },
        { type: 'undoPeopleEdit', commandId: merge },
      ]),
    )
  })

  it('merges with somebody picked from the list, once confirmed', async () => {
    const calls = peopleApi()
    const { user } = renderApp('/people')

    await act(user, nobody, m.person_merge())
    const picker = await dialog(m.person_merge_title())
    await user.type(within(picker).getByRole('combobox'), 'Zoe{Enter}')
    expect(await screen.findByText(m.person_not_in_list())).toBeTruthy()

    await user.clear(within(picker).getByRole('combobox'))
    await user.type(within(picker).getByRole('combobox'), 'Be')
    await user.click(await screen.findByRole('option', { name: /Ben/ }))
    await user.click(within(picker).getByRole('button', { name: m.person_merge_submit() }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([{ type: 'mergePeople', personId: ben.id, otherIds: [nobody.id] }]),
    )
  })

  it('hides somebody from the context menu, and shows them again', async () => {
    const calls = peopleApi()
    const { user } = renderApp('/people')

    await user.pointer({ keys: '[MouseRight]', target: await card(ben) })
    await user.click(await screen.findByRole('menuitem', { name: m.person_hide() }))
    expect(await screen.findByText(m.person_hidden())).toBeTruthy()
    await undo(user)
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setPersonHidden', personId: ben.id, hidden: true },
        { type: 'setPersonHidden', personId: ben.id, hidden: false },
      ]),
    )
  })

  it('chooses the face somebody is shown by', async () => {
    const face = (n: number) => ({ id: faceId(n), assetId: 'a' })
    const calls = peopleApi({
      [`GET /api/people/${ben.id}/faces?offset=0&limit=60`]: () =>
        json(200, { faces: [face(12), face(13)], hasMore: false }),
    })
    const { user } = renderApp('/people')

    await act(user, ben, m.person_cover())
    const faces = await within(await dialog(m.person_cover_title())).findAllByRole('button', { name: /\d$/ })
    expect(faces.map((button) => button.getAttribute('aria-pressed'))).toEqual(['true', 'false'])
    await user.click(faces[1] ?? document.body)
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([{ type: 'setPersonCover', personId: ben.id, faceId: faceId(13) }])
  })
})

describe('a person', () => {
  it('has the same menu on a card, behind its button and at the head of the page', async () => {
    peopleApi()
    const { router, user } = renderApp('/people')
    const items = async () => (await screen.findAllByRole('menuitem')).map((item) => item.textContent)
    const close = async () => {
      await user.keyboard('{Escape}')
      await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    }

    await user.pointer({ keys: '[MouseRight]', target: await card(ben) })
    const onCard = await items()
    expect(onCard[0]).toBe(m.menu_open())
    await close()
    await user.click(within(await card(ben)).getByRole('button', { name: m.person_actions({ name: 'Ben' }) }))
    expect(await items()).toEqual(onCard)
    await user.click(screen.getByRole('menuitem', { name: m.menu_open() }))
    await waitFor(() => expect(router.state.location.pathname).toBe(`/people/${ben.id}`))

    await user.pointer({ keys: '[MouseRight]', target: await screen.findByRole('heading', { level: 2, name: 'Ben' }) })
    expect(await items()).toEqual(onCard.slice(1))
    await user.click(screen.getByRole('menuitem', { name: m.person_rename() }))
    expect(await screen.findByRole('dialog', { name: m.person_rename_title() })).toBeTruthy()
  }, 10_000)

  it('shows their photos in the grid and the viewer', async () => {
    peopleApi()
    const { router, user } = renderApp('/people')

    await user.click(within(await card(ben)).getByRole('link'))
    expect(await screen.findByRole('heading', { level: 2, name: 'Ben' })).toBeTruthy()
    await waitFor(() => expect(tile('a')).not.toBe(document.body))
    await user.click(tile('a'))
    await waitFor(() => expect(router.state.location.pathname).toBe(`/people/${ben.id}/a`))
    await screen.findByRole('dialog')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/people/${ben.id}`))
    await user.click(screen.getByRole('link', { name: m.person_back() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/people'))
  }, 10_000)

  it('takes photos of somebody else away from them, whole stacks at once, and undoes it', async () => {
    const calls = peopleApi()
    const { user } = renderApp(`/people/${ben.id}`)

    await waitFor(() => expect(tile('c')).not.toBe(document.body))
    for (const id of ['a', 'c']) {
      await user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
    }
    const bar = await screen.findByRole('toolbar', { name: m.selection_label() })
    await user.click(within(bar).getByRole('button', { name: m.person_not_named({ name: 'Ben' }) }))

    expect(await screen.findByText(m.person_photos_removed({ count: 3, shown: '3' }))).toBeTruthy()
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
    const rejected = lastId(calls)
    await undo(user)
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        {
          type: 'rejectFaces',
          personId: ben.id,
          faces: { by: 'photos', personId: ben.id, assetIds: ['a', 'c', 'd'] },
        },
        { type: 'undoPeopleEdit', commandId: rejected },
      ]),
    )
  })

  it('gives a photo to somebody else, whether they are known or new', async () => {
    const calls = peopleApi()
    const { user } = renderApp(`/people/${ben.id}`)
    const faces = { by: 'photos', personId: ben.id, assetIds: ['a'] }
    const ask = async () => {
      await waitFor(() => expect(tile('a')).not.toBe(document.body))
      await user.pointer({ keys: '[MouseRight]', target: tile('a') })
      await user.click(await screen.findByRole('menuitem', { name: m.person_somebody_else() }))
      return within(await dialog(m.person_who_title())).getByRole('combobox')
    }

    await user.type(await ask(), 'Carla{Enter}')
    expect(await screen.findByText(m.person_photos_moved({ count: 1, shown: '1', name: 'Carla' }))).toBeTruthy()
    const created = commandsIn(calls)[0]
    expect(created).toEqual({ type: 'createPerson', personId: expect.any(String), faces, name: 'Carla' })
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    await user.type(await ask(), 'An')
    await user.click(await screen.findByRole('option', { name: /Anna/ }))
    await user.click(screen.getByRole('button', { name: m.ui_save() }))
    expect(await screen.findByText(m.person_photos_moved({ count: 1, shown: '1', name: 'Anna' }))).toBeTruthy()
    expect(commandsIn(calls)[1]).toEqual({ type: 'assignFaces', personId: anna.id, faces })
  })

  it('goes to the person they were merged with', async () => {
    peopleApi({
      [`GET /api/timeline/buckets?scope=all&person=${nobody.id}`]: () => json(200, []),
    })
    const { router, user } = renderApp(`/people/${nobody.id}`)

    expect(await screen.findByText(m.person_empty_title())).toBeTruthy()
    await user.click(await screen.findByRole('button', { name: m.person_add_name() }))
    await user.type(within(await dialog(m.person_name_title())).getByRole('combobox'), 'Ben{Enter}')
    await user.click(
      within(await dialog(m.person_same_title({ name: 'Ben' }))).getByRole('button', { name: m.person_same_yes() }),
    )
    await waitFor(() => expect(router.state.location.pathname).toBe(`/people/${ben.id}`))
  })

  it('says when there is no such person, as for those of others', async () => {
    peopleApi({
      [`GET /api/people/${personId(99)}`]: () => apiError(404, 'person_not_found'),
      [`GET /api/timeline/buckets?scope=all&person=${personId(99)}`]: () => json(200, []),
    })
    renderApp(`/people/${personId(99)}`)

    expect(await screen.findByText(m.person_gone_title())).toBeTruthy()
  })
})

describe('suggestions', () => {
  const face = (n: number) => ({ id: faceId(n), assetId: `asset-${n}` })
  const open: PeopleSuggestions = {
    people: [anna, ben, nobody],
    faces: [{ personId: anna.id, faces: [face(20), face(21), face(22)], count: 3 }],
    alike: [{ personId: nobody.id, otherId: ben.id }],
  }
  const reviewApi = (suggestions = open) =>
    peopleApi({
      'GET /api/people?scope=all': () => json(200, list(everybody, { suggestionCount: 4 })),
      'GET /api/people/suggestions?scope=all': () => json(200, suggestions),
    })
  const question = () => screen.findByRole('region', { name: m.people_is_this({ name: 'Anna' }) })

  it('are answered for all faces or for those chosen', async () => {
    const calls = reviewApi()
    const { user } = renderApp('/people')

    await user.click(await screen.findByRole('link', { name: m.people_review({ count: 4, shown: '4' }) }))
    await user.click(within(await question()).getByRole('button', { name: m.face_number({ number: '2' }) }))
    await user.click(within(await question()).getByRole('button', { name: m.people_no_some({ count: 1, shown: '1' }) }))
    expect(await screen.findByText(m.people_faces_refused({ count: 1, shown: '1', name: 'Anna' }))).toBeTruthy()

    const all = m.people_yes_all({ count: 3, shown: '3' })
    await user.click(await within(await question()).findByRole('button', { name: all }))
    expect(await screen.findByText(m.people_faces_confirmed({ count: 3, shown: '3', name: 'Anna' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      { type: 'rejectFaces', personId: anna.id, faces: { by: 'ids', faceIds: [faceId(21)] } },
      { type: 'assignFaces', personId: anna.id, faces: { by: 'ids', faceIds: [20, 21, 22].map(faceId) } },
    ])
  })

  it.each([
    [nobody, ben],
    [ben, nobody],
  ])('make two people one, under the name one has, or keep them apart', async (one, other) => {
    const calls = reviewApi({ ...open, alike: [{ personId: one.id, otherId: other.id }] })
    const { user } = renderApp('/people/review')

    const alike = await screen.findByRole('region', { name: m.people_alike_title() })
    await user.click(within(alike).getByRole('button', { name: m.people_alike_yes() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    await waitFor(() =>
      expect(within(alike).getByRole('button', { name: m.people_alike_no() })).toHaveProperty('disabled', false),
    )
    await user.click(within(alike).getByRole('button', { name: m.people_alike_no() }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'mergePeople', personId: ben.id, otherIds: [nobody.id] },
        { type: 'keepPeopleApart', personId: ben.id, otherId: nobody.id },
      ]),
    )
  })

  it('come to an end', async () => {
    reviewApi({ people: [], faces: [], alike: [] })
    renderApp('/people/review')

    expect(await screen.findByText(m.people_reviewed_title())).toBeTruthy()
  })
})
