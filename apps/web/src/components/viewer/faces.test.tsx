import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { AssetFace } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { faceId, person } from '@/test/people'
import { bucket, detail, entry, personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const [anna, ben, group] = [person(1, 'Anna'), person(2, 'Ben'), person(3, null)]
const refTo = ({ id, name, hidden }: typeof anna) => ({ id, name, hidden })
const face = (n: number, extra: Partial<AssetFace> = {}): AssetFace => ({
  id: faceId(n),
  left: 0.1,
  top: 0.1,
  width: 0.1,
  height: 0.1,
  person: null,
  suggestion: null,
  ...extra,
})

async function openInfo(faces: AssetFace[]) {
  const photo = entry('a', '2024-06')
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 1)]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, [photo]),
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
})
