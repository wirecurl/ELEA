import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Adjustments, Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { json } from '@/test/api'
import { renderApp } from '@/test/app'
import { addMask, named, openMasks, saved, settingsFor } from '@/test/editor-masks'
import { api, edited, editorEnvironment, openEditor, type User } from '@/test/photo-editor'

editorEnvironment()
beforeEach(() => forgetCopiedColour())
afterEach(() => vi.restoreAllMocks())

const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] }, adjustments: { exposure: -1 } }
const withEdit = (settings: Partial<PhotoEdit>) => edited({ settings: { ...UNEDITED, ...settings } })

const openTab = async (user: User, name: string) => {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name }))
  return editor
}

async function set(user: User, editor: HTMLElement, name: string, value: string) {
  const box = await within(editor).findByRole('textbox', { name })
  await user.clear(box)
  await user.type(box, `${value}{Enter}`)
}

describe('an exposure in the editor', () => {
  it('is a new one where there was none, and again after none was left, with undo between', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await set(user, editor, m.edit_exposure(), '-1')
    await set(user, editor, m.edit_contrast(), '5')
    await set(user, editor, m.edit_exposure(), '0')
    await user.click(within(editor).getByRole('button', { name: m.edit_undo() }))

    const { edit, steps } = await saved(user, editor, calls)
    const all = { exposure: -1, process: 2, contrast: 5 }
    expect(edit.adjustments).toEqual(all)
    expect(steps?.map((step) => step.edit.adjustments)).toEqual([
      { exposure: -1, process: 2 },
      all,
      { contrast: 5 },
      all,
    ])
  })

  it('stays an old one in an edit from before, whatever is changed', async () => {
    const calls = api(withEdit({ adjustments: { exposure: 1 } }))
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await user.click(within(editor).getByRole('tab', { name: m.edit_crop() }))
    await user.click(within(editor).getByRole('button', { name: m.action_turn_right() }))
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    await set(user, editor, m.edit_contrast(), '5')
    // The box is empty for a moment, which is an exposure of 0.
    await set(user, editor, m.edit_exposure(), '2')

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.adjustments).toEqual({ exposure: 2, contrast: 5 })
    expect(steps?.some((step) => step.edit.adjustments?.process)).toBe(false)
  })

  it('is a new one in such an edit once none was left', async () => {
    const calls = api(withEdit({ adjustments: { exposure: 1 } }))
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await set(user, editor, m.edit_exposure(), '0')
    await set(user, editor, m.edit_contrast(), '5')
    await set(user, editor, m.edit_exposure(), '1')
    expect((await saved(user, editor, calls)).edit.adjustments).toEqual({ exposure: 1, process: 2, contrast: 5 })
  })

  it('is a new one once 0 was entered, though the box was never left', async () => {
    const calls = api(withEdit({ adjustments: { exposure: 1 } }))
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await set(user, editor, m.edit_exposure(), '0')
    const now = Date.now
    vi.spyOn(Date, 'now').mockImplementation(() => now() + 1500)
    await set(user, editor, m.edit_exposure(), '1')

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.adjustments).toEqual({ exposure: 1, process: 2 })
    expect(steps?.map((step) => step.edit.adjustments)).toEqual([undefined, edit.adjustments])
  })

  it('is that of the photo on a mask, and none is left with the mask', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, m.edit_mask_circle())
    await set(user, editor, m.edit_exposure(), '1')
    const chosen = settingsFor(editor, named(m.edit_mask_circle(), 1))
    await user.click(within(chosen).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: new RegExp(`^${m.edit_mask_delete()}`) }))
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    await set(user, editor, m.edit_contrast(), '5')

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ adjustments: { contrast: 5 }, masks: [] })
    expect(steps?.map((step) => step.edit.adjustments)).toEqual([undefined, { process: 2 }, undefined, { contrast: 5 }])
  })

  it.each<[string, Adjustments, Adjustments]>([
    ['old', {}, { exposure: 0.5 }],
    ['new', { process: 2 }, { exposure: 0.5, process: 2 }],
  ])('that is pasted follows %s ones of masks', async (_, word, result) => {
    const calls = api(withEdit({ adjustments: word, masks: [line] }))
    copyColour(word.process ? { exposure: 0.5 } : { exposure: 0.5, process: 2 })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await user.keyboard('v')
    await waitFor(() =>
      expect(within(editor).getByRole('slider', { name: m.edit_exposure() }).getAttribute('aria-valuenow')).toBe('0.5'),
    )
    expect((await saved(user, editor, calls)).edit.adjustments).toEqual(result)
  })

  it('is an old one for a server that knows no other', async () => {
    const calls = api(undefined, {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 11 }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await set(user, editor, m.edit_exposure(), '-1')
    expect((await saved(user, editor, calls)).edit.adjustments).toEqual({ exposure: -1 })
  })
})
