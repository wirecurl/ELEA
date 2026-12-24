import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { AssetFace } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { cutAway, face, faceId, person } from '@/test/people'
import { bucket, detail, entry, personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const [anna, ben, group] = [person(1, 'Anna'), person(2, 'Ben'), person(3, null)]
const refTo = ({ id, name, hidden }: typeof anna) => ({ id, name, hidden })

async function openInfo(faces: AssetFace[]) {
  const photo = entry('a', '2024-06')
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 1)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [photo]),
    'GET /api/assets/a': () => json(200, detail(photo, { faces })),
    'GET /api/people?scope=all': () => json(200, { enabled: true, people: [anna, ben, group], suggestionCount: 0 }),
    'POST /api/commands': applied,
  })
  const { user } = renderApp('/photos/a')
  await screen.findByRole('dialog')
  await user.keyboard('i')
  const info = await screen.findByRole('complementary', { name: m.viewer_info() })
  await within(info).findByText(m.info_people())
  return { calls, user, info: within(info) }
}

const ids = (n: number) => ({ by: 'ids', faceIds: [faceId(n)] })

describe('the people in a photo', () => {
  it('link to their page, and a wrong one is taken off or given to somebody else', async () => {
    const { calls, user, info } = await openInfo([face(1, { person: refTo(anna) })])

    expect(info.getByRole('link', { name: 'Anna' }).getAttribute('href')).toBe(`/people/${anna.id}`)
    const menu = async (item: string) => {
      await user.click(info.getByRole('button', { name: m.person_actions({ name: 'Anna' }) }))
      await user.click(await screen.findByRole('menuitem', { name: item }))
    }
    await menu(m.person_not_named({ name: 'Anna' }))
    expect(await screen.findByText(m.face_not_named({ name: 'Anna' }))).toBeTruthy()
    await menu(m.person_use_as_cover())
    expect(await screen.findByText(m.person_cover_set())).toBeTruthy()
    await menu(m.person_somebody_else())
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Be')
    await user.click(await screen.findByRole('option', { name: /Ben/ }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    expect(await screen.findByText(m.face_assigned({ name: 'Ben' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      { type: 'rejectFaces', personId: anna.id, faces: ids(1) },
      { type: 'setPersonCover', personId: anna.id, faceId: faceId(1) },
      { type: 'assignFaces', personId: ben.id, faces: ids(1) },
    ])
  })

  it('have the same menu with a right click, and not that of the photo', async () => {
    const { user, info } = await openInfo([face(1, { person: refTo(anna) })])

    await user.pointer({ keys: '[MouseRight]', target: info.getByRole('link', { name: 'Anna' }) })
    expect(await screen.findByRole('menuitem', { name: m.person_use_as_cover() })).toBeTruthy()
    expect(screen.getAllByRole('menu')).toHaveLength(1)
    expect(screen.queryByRole('menuitem', { name: m.action_edit() })).toBeNull()
  })

  it('are asked about where the server is not sure', async () => {
    const { calls, user, info } = await openInfo([
      face(1, { suggestion: refTo(anna) }),
      face(2, { suggestion: refTo(ben) }),
    ])

    expect(info.getByText(m.people_is_this({ name: 'Anna' }))).toBeTruthy()
    await user.click(info.getByRole('button', { name: m.face_yes({ name: 'Anna' }) }))
    await user.click(info.getByRole('button', { name: m.person_not_named({ name: 'Ben' }) }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'assignFaces', personId: anna.id, faces: ids(1) },
        { type: 'rejectFaces', personId: ben.id, faces: ids(2) },
      ]),
    )
  })

  it('are named as a whole group, or alone where the face is in none', async () => {
    const { calls, user, info } = await openInfo([face(1, { person: refTo(group) }), face(2)])
    const name = async (index: number, text: string) => {
      await user.click(info.getAllByRole('button', { name: m.person_add_name() })[index] ?? document.body)
      const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
      await user.type(within(dialog).getByRole('combobox'), text)
      return dialog
    }

    await name(0, 'Carla{Enter}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.person_name_title() })).toBeNull())
    await name(1, 'Dora{Enter}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.person_name_title() })).toBeNull())
    await name(0, 'Anna{Enter}')
    await user.click(await screen.findByRole('button', { name: m.person_same_yes() }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'renamePerson', personId: group.id, name: 'Carla' },
        { type: 'createPerson', personId: expect.any(String), faces: ids(2), name: 'Dora' },
        { type: 'mergePeople', personId: anna.id, otherIds: [group.id] },
      ]),
    )
  })

  it('come before the faces of a crowd, which wait behind a button', async () => {
    const crowd = Array.from({ length: 12 }, (_, index) => face(index + 10))
    const { user, info } = await openInfo([...crowd, face(1, { person: refTo(anna) })])

    const rows = () => info.getAllByRole('listitem').filter((row) => row.querySelector('img[src*="/faces/"]'))
    expect(rows()).toHaveLength(4)
    expect(within(rows()[0] ?? document.body).getByRole('link', { name: 'Anna' })).toBeTruthy()
    await user.click(info.getByRole('button', { name: m.faces_more({ count: 9, shown: '9' }) }))
    expect(rows()).toHaveLength(13)
  })

  it('come last where the edit cut them away, and only with a name', async () => {
    const { user, info } = await openInfo([
      face(1, { ...cutAway, person: refTo(anna), drawn: true }),
      face(2, { ...cutAway }),
      face(3, { ...cutAway, suggestion: refTo(ben) }),
      face(4, { person: refTo(ben), drawn: true }),
    ])
    const rows = info.getAllByRole('listitem').filter((row) => row.querySelector('img[src*="/faces/"]'))
    expect(rows.map((row) => within(row).getByRole('link').textContent)).toEqual(['Ben', 'Anna'])
    expect(rows.map((row) => within(row).queryByText(m.face_cut_away()) !== null)).toEqual([false, true])

    await user.click(info.getByRole('button', { name: m.person_actions({ name: 'Anna' }) }))
    expect(await screen.findByRole('menuitem', { name: m.face_frame_remove() })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: m.face_frame_move() })).toBeNull()
  })

  it('are nobody where the edit cut away only faces without a name', async () => {
    const { info } = await openInfo([face(1, { ...cutAway })])
    expect(info.getByText(m.info_people_none())).toBeTruthy()
  })
})
