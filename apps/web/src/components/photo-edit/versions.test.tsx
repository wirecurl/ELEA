import { screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { EditHistoryEntry, PhotoEdit, PhotoVersion, VersionRefusal } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { MAX_VERSIONS } from '@/lib/versions'
import { m } from '@/paraglide/messages'
import { type ApiCall, commandOf, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import {
  api,
  edited,
  editorEnvironment,
  findEditor,
  openEditor,
  photo,
  type User,
  wideWindow,
} from '@/test/photo-editor'
import { detail } from '@/test/timeline'

editorEnvironment()

const contrast = (value: number): PhotoEdit => ({ ...UNEDITED, adjustments: { contrast: value } })
const print: PhotoVersion = { name: 'Print', edit: contrast(40) }

async function open(edit: PhotoEdit | null, versions?: PhotoVersion[], overrides: Parameters<typeof api>[1] = {}) {
  wideWindow(true)
  const calls = api(edit && edited({ settings: edit }), overrides, { versions })
  const { user } = renderApp('/photos/a')
  return { user, calls, editor: await openEditor(user) }
}
const refusing = (versionRefused: VersionRefusal) => (call: ApiCall) =>
  json(200, { id: commandOf(call).id, appliedAt: '2026-12-22T12:00:00Z', versionRefused })

async function menuEntry(user: User, editor: HTMLElement) {
  await user.click(within(editor).getByRole('button', { name: m.menu_more() }))
  return screen.findByRole('menuitem', { name: new RegExp(m.version_save()) })
}
async function askName(user: User, editor: HTMLElement) {
  await user.click(await menuEntry(user, editor))
  const ask = await screen.findByRole('dialog', { name: m.version_save_title() })
  return { ask, field: within(ask).getByRole('textbox', { name: m.name() }) }
}
const editorGone = () => waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())

describe('saving as a new version', () => {
  it('keeps what the photo has shown so far, too', async () => {
    const { user, calls, editor } = await open(contrast(20))
    await user.keyboard('r')
    const { ask, field } = await askName(user, editor)
    expect(field).toHaveProperty('value', 'Version 2')
    expect(within(ask).getByText(m.version_save_earlier({ name: 'Version 1' }))).toBeTruthy()
    // The name of the one before gives way to that of the new one.
    await user.clear(field)
    await user.type(field, 'Version 1')
    expect(within(ask).getByText(m.version_save_earlier({ name: 'Version 2' }))).toBeTruthy()
    await user.keyboard('{Enter}')

    expect(await screen.findByText(m.version_saved({ name: 'Version 1' }))).toBeTruthy()
    await editorGone()
    expect(commandsIn(calls)).toMatchObject([
      {
        type: 'setPhotoEdit',
        assetId: 'a',
        edit: { ...contrast(20), quarterTurns: 1 },
        keep: { name: 'Version 1', earlier: 'Version 2' },
      },
    ])
  })

  it('gives the original no name', async () => {
    const { user, calls, editor } = await open(null)
    await user.keyboard('r')
    const { ask, field } = await askName(user, editor)
    expect(field).toHaveProperty('value', 'Version 1')
    expect(within(ask).queryByText(/kept as/)).toBeNull()
    await user.keyboard('{Enter}')
    await editorGone()
    expect(commandsIn(calls)).toMatchObject([{ keep: { name: 'Version 1' } }])
    expect(commandsIn(calls)[0]).not.toHaveProperty('keep.earlier')
  })

  it('says that a name is taken from the version that has it', async () => {
    const { user, calls, editor } = await open(contrast(40), [print])
    await user.keyboard('r')
    const { ask, field } = await askName(user, editor)
    await user.clear(field)
    await user.type(field, 'Print')
    expect(within(ask).getByText(m.version_moves({ name: 'Print' }))).toBeTruthy()
    await user.keyboard('{Enter}')
    await editorGone()
    expect(commandsIn(calls)).toMatchObject([{ keep: { name: 'Print' } }])
  })

  it('gives a state a name without another change', async () => {
    const { user, calls, editor } = await open(contrast(20))
    await askName(user, editor)
    await user.keyboard('{Enter}')
    await editorGone()
    expect(commandsIn(calls)).toMatchObject([{ type: 'setPhotoEdit', edit: contrast(20), keep: { name: 'Version 1' } }])
  })

  it('is not for what is a version already', async () => {
    const { user, editor } = await open(contrast(40), [print])
    const entry = await menuEntry(user, editor)
    expect(entry.getAttribute('aria-disabled')).toBe('true')
    expect(entry.textContent).toContain(m.version_kept_already({ name: 'Print' }))
  })

  it('is not for the original', async () => {
    const { user, editor } = await open(null)
    const entry = await menuEntry(user, editor)
    expect(entry.getAttribute('aria-disabled')).toBe('true')
    expect(entry.textContent).toContain(m.edit_is_original())
  })

  it('is not offered by a server that keeps none', async () => {
    const { user, editor } = await open(contrast(20), undefined, {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 8 }),
    })
    await user.click(within(editor).getByRole('button', { name: m.menu_more() }))
    await screen.findByRole('menu')
    expect(screen.queryByRole('menuitem', { name: new RegExp(m.version_save()) })).toBeNull()
  })

  it('keeps the edit when the server refuses the name, and says why', async () => {
    const { user, editor } = await open(contrast(20), undefined, { 'POST /api/commands': refusing('tooManyVersions') })
    await user.keyboard('r')
    await askName(user, editor)
    await user.keyboard('{Enter}')
    expect(await screen.findByText(m.edit_saved())).toBeTruthy()
    expect(screen.getByText(m.version_refused_many({ max: '20' }))).toBeTruthy()
    expect(screen.queryByText(m.version_saved({ name: 'Version 2' }))).toBeNull()
    await editorGone()
  })

  it('asks for a name that is taken once there are as many as can be', async () => {
    const versions = Array.from({ length: MAX_VERSIONS }, (_, index) => ({
      name: `Version ${index + 1}`,
      edit: contrast(index + 1),
    }))
    const { user, calls, editor } = await open(contrast(50), versions)
    await user.keyboard('r')
    const { ask, field } = await askName(user, editor)
    await user.keyboard('{Enter}')
    expect(within(ask).getByText(m.error_too_many_versions())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.clear(field)
    await user.type(field, 'Version 3{Enter}')
    await editorGone()
    // There is no room for what was shown before.
    expect(commandsIn(calls)).toMatchObject([{ keep: { name: 'Version 3' } }])
    expect(commandsIn(calls)[0]).not.toHaveProperty('keep.earlier')
  })

  it('leaves the editor as it was when it is not to be', async () => {
    const { user, calls, editor } = await open(contrast(20))
    await user.keyboard('r')
    await askName(user, editor)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.version_save_title() })).toBeNull())
    expect(await findEditor()).toBe(editor)
    expect(commandsIn(calls)).toEqual([])
  })
})

const entry = (id: number, edit: PhotoEdit): EditHistoryEntry => ({
  id,
  action: 'edited',
  author: { id: 'u', name: 'Anna' },
  createdAt: `2026-12-0${id}T10:00:00Z`,
  edit,
  steps: [],
  undone: false,
})

describe('versions in the history', () => {
  /** The history of a photo that shows contrast 40 after 20, on a server that keeps names. */
  async function history(versions: PhotoVersion[] = []) {
    let kept = versions
    const opened = await open(contrast(40), undefined, {
      'GET /api/assets/a': () => json(200, detail(photo, { edit: edited({ settings: contrast(40) }), versions: kept })),
      'GET /api/assets/a/edits': () => json(200, { entries: [entry(1, contrast(20)), entry(2, contrast(40))] }),
      'POST /api/commands': (call) => {
        const { id, command } = commandOf(call)
        if (command.type === 'keepPhotoVersion') kept = [...kept, { name: command.name, edit: command.edit }]
        if (command.type === 'dropPhotoVersion') kept = kept.filter(({ name }) => name !== command.name)
        return json(200, { id, appliedAt: '2026-12-22T12:00:00Z' })
      },
    })
    await opened.user.keyboard('h')
    const list = await screen.findByRole('region', { name: m.history_saved() })
    await within(list).findAllByRole('button', { name: m.version_keep() })
    const rows = () => within(list).getAllByRole('listitem')
    return { ...opened, rows }
  }

  it('bear their names, with what was done below', async () => {
    const { rows } = await history([print])
    expect(rows().map((row) => row.textContent)).toEqual([
      expect.stringMatching(/^PrintContrast \+40 · Anna/),
      expect.stringMatching(/^Contrast \+20Anna/),
      m.history_original(),
    ])
    expect(within(rows()[0]).getByRole('button', { name: m.version_drop() })).toBeTruthy()
    // The original is always there.
    expect(within(rows()[2]).queryByRole('button', { name: m.version_keep() })).toBeNull()
  })

  it('are made of an earlier state and let go of again, while the photo stays as it is', async () => {
    const { user, calls, rows } = await history()
    await user.click(within(rows()[1]).getByRole('button', { name: m.version_keep() }))
    const ask = await screen.findByRole('dialog', { name: m.version_keep() })
    await user.type(within(ask).getByRole('textbox', { name: m.name() }), ' pale{Enter}')
    await waitFor(() => expect(rows()[1].textContent).toMatch(/^Version 1 pale/))
    await user.click(within(rows()[1]).getByRole('button', { name: m.version_drop() }))
    await waitFor(() => expect(rows()[1].textContent).toMatch(/^Contrast \+20/))
    expect(rows()).toHaveLength(3)
    expect(commandsIn(calls)).toEqual([
      { type: 'keepPhotoVersion', assetId: 'a', name: 'Version 1 pale', edit: contrast(20) },
      { type: 'dropPhotoVersion', assetId: 'a', name: 'Version 1 pale' },
    ])
  })
})
