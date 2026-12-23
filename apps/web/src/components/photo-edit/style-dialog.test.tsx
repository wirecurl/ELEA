import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'

import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, commandOf, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, openEditor, save, type User, viewer } from '@/test/photo-editor'

editorEnvironment()
beforeEach(() => forgetCopiedColour())

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body

async function selectAll() {
  const { user } = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
  for (const id of ['a', 'v'])
    await user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  return { user, bar: await screen.findByRole('toolbar', { name: m.selection_label() }) }
}

/** Opens what the last button of the bar offers for editing. */
async function openEditing(user: User, bar: HTMLElement) {
  await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.action_edit() }))
}

async function chooseStyle(user: User, bar: HTMLElement) {
  await openEditing(user, bar)
  // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
  fireEvent.click(await screen.findByRole('menuitem', { name: m.action_style() }))
}

describe('looks for a selection', () => {
  it('lays a preset over the photos as strong as wanted, and takes it back', async () => {
    const warm = {
      id: 'p',
      name: 'Warm',
      group: null,
      adjustments: { temperature: 20 },
      notes: [],
      createdAt: '2026-12-01T10:00:00Z',
    }
    const calls = api(null, { 'GET /api/presets': () => json(200, [warm]) })
    const { user, bar } = await selectAll()
    await chooseStyle(user, bar)
    // The video among them is left out.
    const dialog = await screen.findByRole('dialog', { name: m.style_title({ count: 1, shown: '1' }) })
    const apply = within(dialog).getByRole('button', { name: m.style_apply({ count: 1, shown: '1' }) })
    expect(apply.hasAttribute('disabled')).toBe(true)
    expect(within(dialog).queryByRole('radio', { name: m.edit_look_none() })).toBeNull()

    await user.click(await within(dialog).findByRole('combobox', { name: m.edit_looks_collection() }))
    await user.click(await screen.findByRole('option', { name: m.edit_looks_ungrouped() }))
    await user.click(within(dialog).getByRole('radio', { name: 'Warm' }))
    act(() => within(dialog).getByRole('slider', { name: m.edit_look_strength() }).focus())
    await user.keyboard('{Shift>}{ArrowLeft}{ArrowLeft}{/Shift}')
    await user.click(apply)

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([
      {
        type: 'adjustPhotos',
        assetIds: ['a'],
        adjustments: { temperature: 20 },
        strength: 80,
        mode: 'style',
        name: 'Warm',
      },
    ])
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    const { id } = commandOf(calls.find((call) => call.path === '/api/commands'))
    expect(commandsIn(calls)[1]).toEqual({ type: 'undoPhotoEdit', commandId: id })
  })

  it('stays open when the look cannot be applied', async () => {
    api(null, { 'POST /api/commands': () => apiError(400, 'unknown_look') })
    const { user, bar } = await selectAll()
    await chooseStyle(user, bar)
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('radio', { name: m.look_deep() }))
    await user.click(within(dialog).getByRole('button', { name: m.style_apply({ count: 1, shown: '1' }) }))

    expect(await screen.findByText(m.error_unknown_look())).toBeTruthy()
    expect(within(dialog).getByRole('radio', { name: m.look_deep() }).getAttribute('aria-checked')).toBe('true')
  })
})

describe('copying light and colour', () => {
  it('gives them to other photos, from the viewer to a selection', async () => {
    const adjustments = { exposure: 1, look: { name: 'mist', strength: 50 } }
    const calls = api(edited({ settings: { ...UNEDITED, quarterTurns: 1, adjustments } }))
    const { user, router } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('v')
    expect(await screen.findByText(m.colour_paste_none({ key: 'C' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    expect(screen.getByText(m.colour_copied_hint({ key: 'V' }))).toBeTruthy()
    await user.keyboard('v')

    const pasted = { type: 'adjustPhotos', assetIds: ['a'], adjustments, strength: 100, mode: 'replace' }
    await waitFor(() => expect(commandsIn(calls)).toEqual([pasted]))
    await user.keyboard('{Control>}v{/Control}')
    await waitFor(() => expect(commandsIn(calls)).toEqual([pasted, pasted]))
    await user.keyboard('{Meta>}v{/Meta}')
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(3))
    expect(router.state.location.pathname).toBe('/photos/a')
  })

  it('says when there is nothing to copy, and says why not for several photos', async () => {
    const calls = api()
    const { user, bar } = await selectAll()
    const item = async (name: string | RegExp) => screen.findByRole('menuitem', { name })
    await openEditing(user, bar)
    expect(await item(m.action_style())).toBeTruthy()
    const blocked = [
      [m.action_colour_copy(), m.colour_copy_several()],
      [m.action_colour_paste(), m.colour_paste_none({ key: 'C' })],
    ] as const
    for (const [name, reason] of blocked) {
      const entry = await item(new RegExp(`^${name}`))
      expect(entry.getAttribute('aria-disabled')).toBe('true')
      expect(within(entry).getByText(reason)).toBeTruthy()
    }
    await user.keyboard('{Escape}{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copy_several())).toBeTruthy()
    await user.click(within(bar).getByRole('button', { name: m.selection_clear() }))

    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await item(m.action_edit()))
    fireEvent.click(await item(m.action_colour_copy()))
    expect(await screen.findByText(m.colour_copy_none())).toBeTruthy()
    await user.keyboard('v')
    expect(commandsIn(calls)).toEqual([])
  })

  it('takes both keys on the focused tile and on a selection, whose videos stay as they are', async () => {
    const adjustments = { contrast: 20 }
    const calls = api(edited({ settings: { ...UNEDITED, adjustments } }))
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
    tile('a').focus()
    await user.keyboard('{Control>}c{/Control}')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    for (const id of ['a', 'v'])
      await user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
    await user.keyboard('{Control>}v{/Control}')
    await waitFor(() => expect(commandsIn(calls)).toMatchObject([{ assetIds: ['a'], adjustments, mode: 'replace' }]))
  })

  it('says that videos have none', async () => {
    const calls = api()
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
    tile('v').focus()
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_only_photos())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('leaves selected text to the browser', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { contrast: 20 } } }))
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()
    getSelection()?.selectAllChildren(dialog)
    expect(fireEvent.keyDown(dialog, { key: 'c', ctrlKey: true })).toBe(true)
    expect(fireEvent.keyDown(dialog, { key: 'v', ctrlKey: true })).toBe(true)
    expect(screen.queryByText(m.colour_copied())).toBeNull()
    getSelection()?.removeAllRanges()
    expect(fireEvent.keyDown(dialog, { key: 'c', ctrlKey: true })).toBe(false)
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    // The other keys of the browser stay its own.
    expect(fireEvent.keyDown(dialog, { key: 'r', ctrlKey: true })).toBe(true)
    await user.keyboard('{Escape}')
    expect(commandsIn(calls)).toEqual([])
  })

  it('takes the settings of the editor as they are now, and pastes them as one step', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('v')
    expect(await screen.findByText(m.colour_paste_none({ key: 'C' }))).toBeTruthy()
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copy_none())).toBeTruthy()

    copyColour({ exposure: 1, contrast: 20 })
    await user.keyboard('r{Control>}v{/Control}')
    await user.keyboard('{Control>}z{/Control}c')
    expect(screen.queryByText(m.colour_copied())).toBeNull()
    await user.keyboard('{Control>}y{/Control}{Control>}c{/Control}')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    await save(user, editor)
    await waitFor(() =>
      expect(commandsIn(calls)).toMatchObject([
        { type: 'setPhotoEdit', edit: { quarterTurns: 1, adjustments: { exposure: 1, contrast: 20 } } },
      ]),
    )
  })
})
