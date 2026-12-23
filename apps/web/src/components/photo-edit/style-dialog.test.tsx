import { act, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'

import { copyColour } from '@/lib/copied-colour'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, commandOf, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, type User, viewer } from '@/test/photo-editor'

editorEnvironment()
beforeEach(() => copyColour(undefined))

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body

async function selectAll() {
  const { user } = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
  for (const id of ['a', 'v'])
    await user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  return { user, bar: await screen.findByRole('toolbar', { name: m.selection_label() }) }
}

async function chooseItem(user: User, bar: HTMLElement, name: string) {
  await user.click(within(bar).getByRole('button', { name: m.action_colour() }))
  await user.click(await screen.findByRole('menuitem', { name: new RegExp(name) }))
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
    await chooseItem(user, bar, m.action_style())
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
    await chooseItem(user, bar, m.action_style())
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
    // Nothing is copied yet.
    await user.keyboard('v')
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    await user.keyboard('v')

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toEqual({
      type: 'adjustPhotos',
      assetIds: ['a'],
      adjustments,
      strength: 100,
      mode: 'replace',
    })
    expect(router.state.location.pathname).toBe('/photos/a')
  })

  it('says when there is nothing to copy, and offers it for a single photo only', async () => {
    const calls = api()
    const { user, bar } = await selectAll()
    await user.click(within(bar).getByRole('button', { name: m.action_colour() }))
    const item = async (name: string) => screen.findByRole('menuitem', { name: new RegExp(name) })
    expect((await item(m.action_colour_copy())).getAttribute('aria-disabled')).toBe('true')
    expect((await item(m.action_colour_paste())).getAttribute('aria-disabled')).toBe('true')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.click(within(bar).getByRole('button', { name: m.selection_clear() }))

    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await item(m.action_colour_copy()))
    expect(await screen.findByText(m.colour_copy_none())).toBeTruthy()
    await user.keyboard('v')
    expect(commandsIn(calls)).toEqual([])
  })
})
