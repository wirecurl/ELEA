import { act, screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { Preset } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, openEditor, save, type User } from '@/test/photo-editor'

editorEnvironment()

const preset = (id: string, extra: Partial<Preset> = {}): Preset => ({
  id,
  name: `Preset ${id}`,
  adjustments: { contrast: 40, saturation: -20 },
  notes: [],
  createdAt: '2026-12-01T10:00:00Z',
  ...extra,
})

async function openLooks(user: User, presets: Preset[] = []) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_looks() }))
  await within(editor).findByRole('radio', { name: m.edit_look_none() })
  if (presets.length > 0) await within(editor).findByRole('combobox', { name: m.edit_looks_collection() })
  return editor
}

async function showCollection(user: User, editor: HTMLElement, name: string) {
  await user.click(within(editor).getByRole('combobox', { name: m.edit_looks_collection() }))
  await user.click(await screen.findByRole('option', { name }))
}

const look = (editor: HTMLElement, name: string) => within(editor).getByRole('radio', { name })
const strength = (editor: HTMLElement) => within(editor).getByRole('slider', { name: m.edit_look_strength() })

describe('looks in the editor', () => {
  it('lays a look over the settings, as strong as wanted, and takes it off again', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { exposure: 0.5 } } }))
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(look(editor, m.edit_look_none()).getAttribute('aria-checked')).toBe('true')
    expect(strength(editor).hasAttribute('disabled')).toBe(true)

    await user.click(look(editor, m.look_golden()))
    await user.click(look(editor, m.look_silver()))
    act(() => strength(editor).focus())
    await user.keyboard('{Shift>}{ArrowLeft}{ArrowLeft}{ArrowLeft}{/Shift}')
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('70')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command.edit.adjustments).toEqual({ exposure: 0.5, look: { name: 'silver', strength: 70 } })
    expect(command.steps?.map(({ edit }) => edit.adjustments?.look)).toEqual([
      { name: 'golden', strength: 100 },
      { name: 'silver', strength: 100 },
      { name: 'silver', strength: 70 },
    ])
  })

  it('changes the strength of a look that was saved before', async () => {
    api(edited({ settings: { ...UNEDITED, adjustments: { tint: 10, look: { name: 'mist', strength: 40 } } } }))
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(look(editor, m.look_mist()).getAttribute('aria-checked')).toBe('true')
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('40')

    // Down to nothing and up again, the look is still there.
    act(() => strength(editor).focus())
    await user.keyboard('{Home}{ArrowRight}')
    expect(look(editor, m.look_mist()).getAttribute('aria-checked')).toBe('true')
    await user.click(look(editor, m.edit_look_none()))
    expect(strength(editor).hasAttribute('disabled')).toBe(true)
  })

  it('tries presets one after the other, each over what the photo had', async () => {
    const presets = [
      preset('1', { name: 'Bright', group: 'Travel', adjustments: { exposure: 1, contrast: 40 } }),
      preset('2', { name: 'Soft', group: 'Travel', adjustments: { contrast: -40 } }),
      preset('3', { name: 'Alone' }),
    ]
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { shadows: 30, tint: 5 } } }), {
      'GET /api/presets': () => json(200, presets),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user, presets)
    await showCollection(user, editor, 'Travel')
    expect(within(editor).queryByRole('radio', { name: 'Alone' })).toBeNull()

    await user.click(look(editor, 'Bright'))
    await user.click(look(editor, 'Soft'))
    act(() => strength(editor).focus())
    await user.keyboard('{Shift>}{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}{/Shift}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    // The exposure of the first is gone with it; the photo keeps its own white balance.
    expect(command.edit.adjustments).toEqual({ contrast: -20, tint: 5 })
    expect(command.steps?.map(({ name }) => name)).toEqual(['Bright', 'Soft', 'Soft'])
  })

  it('says what a preset leaves out', async () => {
    const presets = [
      preset('1', { notes: [{ kind: 'grain' }, { kind: 'profile', detail: 'Portrait' }, { kind: 'parametricCurve' }] }),
    ]
    api(null, { 'GET /api/presets': () => json(200, presets) })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user, presets)
    await showCollection(user, editor, m.edit_looks_ungrouped())
    await user.click(look(editor, 'Preset 1'))

    expect(await within(editor).findByText(/grain and profile “Portrait”/)).toBeTruthy()
    expect(within(editor).getByText(m.preset_close({ notes: m.preset_note_parametric_curve() }))).toBeTruthy()
  })

  it('offers the built-in looks when the presets cannot be loaded', async () => {
    api(null, { 'GET /api/presets': () => apiError(500, 'internal_error') })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)

    expect(look(editor, m.look_clear())).toBeTruthy()
    expect(within(editor).queryByRole('combobox', { name: m.edit_looks_collection() })).toBeNull()
  })
})

describe('saving a preset', () => {
  it('keeps light and colour under a name in a new group, without what fits only one photo', async () => {
    let presets: Preset[] = []
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { exposure: 1, tint: 4, contrast: 20 } } }), {
      'GET /api/presets': () => json(200, presets),
      'POST /api/presets': () => {
        const created = preset('n', { name: 'Mine', group: 'New', adjustments: { contrast: 20 } })
        presets = [created]
        return json(201, created)
      },
    })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_look_save() }))
    const dialog = await screen.findByRole('dialog', { name: m.preset_save_title() })
    await user.click(within(dialog).getByRole('combobox', { name: m.preset_group() }))
    await user.click(await screen.findByRole('option', { name: m.preset_group_new() }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    expect(within(dialog).getAllByText(m.name_missing())).toHaveLength(2)

    // What is typed are no shortcuts of the editor.
    await user.type(within(dialog).getByRole('textbox', { name: m.name() }), 'Mirror')
    await user.type(within(dialog).getByRole('textbox', { name: m.preset_group_name() }), 'New')
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    expect(await screen.findByText(m.preset_saved({ name: 'Mine' }))).toBeTruthy()
    const sent = calls.find((call) => call.method === 'POST' && call.path === '/api/presets')
    expect(sent?.body).toEqual({ name: 'Mirror', group: 'New', adjustments: { contrast: 20 } })
    expect(await within(editor).findByRole('combobox', { name: m.edit_looks_collection() })).toBeTruthy()
    expect(within(editor).getByRole('button', { name: m.edit_undo() }).getAttribute('aria-disabled')).toBe('true')
  })

  it('keeps exposure and white balance when there is nothing else, and stays open when it fails', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { exposure: 1 } } }), {
      'POST /api/presets': () => apiError(409, 'too_many_presets'),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_look_save() }))
    const dialog = await screen.findByRole('dialog', { name: m.preset_save_title() })
    expect(within(dialog).getByRole('switch').getAttribute('aria-checked')).toBe('true')
    await user.type(within(dialog).getByRole('textbox', { name: m.name() }), 'Bright{Enter}')

    expect(await screen.findByText(m.error_too_many_presets())).toBeTruthy()
    expect(calls.find((call) => call.path === '/api/presets' && call.method === 'POST')?.body).toMatchObject({
      group: null,
      adjustments: { exposure: 1 },
    })
    expect(screen.getByRole('dialog', { name: m.preset_save_title() })).toBeTruthy()
  })

  it('has nothing to keep of a photo without light and colour', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(within(editor).getByRole('button', { name: m.edit_look_save() }).hasAttribute('disabled')).toBe(true)
  })
})
