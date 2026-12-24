import { act, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Preset } from '@/lib/api/schema.gen'
import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, fitted, openEditor, save, type User } from '@/test/photo-editor'

editorEnvironment()
beforeEach(() => forgetCopiedColour())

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
const wand = (editor: HTMLElement) => within(editor).getByRole('button', { name: m.edit_look_fit() })

/** The edit that was saved last. */
function savedEdit(calls: ApiCall[]) {
  const command = commandsIn(calls).at(-1)
  if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
  return command
}
const checked = (editor: HTMLElement, name: string) => look(editor, name).getAttribute('aria-checked') === 'true'
const fittings = (calls: ApiCall[]) => calls.filter(({ path }) => path === '/api/assets/a/fitted')

describe('looks in the editor', () => {
  it('lays a fitted look on what the user made, as strong as wanted, and takes it off again', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { contrast: 10 } } }))
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(checked(editor, m.edit_look_none())).toBe(true)
    expect(within(editor).queryByRole('slider', { name: m.edit_look_strength() })).toBeNull()

    await user.click(look(editor, m.look_golden()))
    await waitFor(() => expect(checked(editor, m.look_golden())).toBe(true))
    await user.click(look(editor, m.look_silver()))
    act(() => strength(editor).focus())
    await user.keyboard('{Shift>}{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}{/Shift}')
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('50')
    await user.click(look(editor, m.edit_look_none()))
    await user.click(within(editor).getByRole('button', { name: m.edit_undo() }))
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('50')
    // Neither the strength nor another look needs the server again.
    expect(fittings(calls).map(({ body }) => body)).toEqual([
      { edit: { ...UNEDITED, adjustments: { contrast: 10 } }, looks: true, presetIds: [] },
    ])
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const { edit, style, steps } = savedEdit(calls)
    expect(edit.adjustments).toEqual({ exposure: 0.25, contrast: 10, look: { name: 'silver', strength: 40 } })
    expect(style).toEqual({
      adjustments: { look: { name: 'silver', strength: 100 } },
      strength: 50,
      own: { contrast: 10 },
      fitted: { exposure: 0.5, contrast: 10, look: { name: 'silver', strength: 80 } },
    })
    expect(steps?.map((step) => [step.style?.adjustments?.look?.name, step.style?.strength])).toEqual([
      ['golden', 100],
      ['silver', 100],
      ['silver', 50],
      [undefined, undefined],
      ['silver', 50],
    ])
  })

  it('brings the strength of the chosen look into view, once for each', async () => {
    const scroll = vi.spyOn(HTMLElement.prototype, 'scrollIntoView')
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    const shows = () =>
      scroll.mock.contexts.filter((element) => element instanceof HTMLElement && element.role === 'group').length
    await user.click(look(editor, m.look_deep()))
    await waitFor(() => expect(checked(editor, m.look_deep())).toBe(true))
    expect(shows()).toBe(1)
    act(() => strength(editor).focus())
    await user.keyboard('{ArrowLeft}{ArrowLeft}')
    expect(shows()).toBe(1)
    await user.click(look(editor, m.look_mist()))
    expect(shows()).toBe(2)
  })

  it('corrects a photo without a look, first in the list and with a strength of its own', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(
      within(editor)
        .getAllByRole('radio')
        .map(({ textContent }) => textContent)
        .slice(0, 3),
    ).toEqual([m.edit_look_none(), m.look_auto(), m.look_clear()])
    await user.click(look(editor, m.look_auto()))
    const number = await within(editor).findByRole('textbox', { name: m.edit_look_strength() })
    await user.clear(number)
    await user.type(number, '40{Enter}')
    // The correction is nothing but fitted.
    expect(wand(editor).getAttribute('aria-disabled')).toBe('true')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const { edit, style } = savedEdit(calls)
    expect(edit.adjustments).toEqual({ exposure: 0.2 })
    expect(style).toEqual({ strength: 40, fitted: { exposure: 0.5 } })
  })

  it('finds a saved style where it was, and leaves what is then changed by hand at every strength', async () => {
    const style = {
      adjustments: { look: { name: 'mist', strength: 100 } },
      strength: 50,
      own: { tint: 10 },
      fitted: { tint: 10, exposure: 1, look: { name: 'mist', strength: 80 } },
    }
    const adjustments = { exposure: 0.5, tint: 10, look: { name: 'mist', strength: 40 } }
    const calls = api(edited({ settings: { ...UNEDITED, adjustments }, style }))
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(checked(editor, m.look_mist())).toBe(true)
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('50')

    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    act(() => within(editor).getByRole('slider', { name: m.edit_contrast() }).focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    await user.click(within(editor).getByRole('tab', { name: m.edit_looks() }))
    act(() => strength(editor).focus())
    await user.keyboard('{End}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const { edit, style: kept } = savedEdit(calls)
    expect(edit.adjustments).toEqual({ ...style.fitted, contrast: 10 })
    expect(kept).toEqual({
      ...style,
      strength: 100,
      own: { contrast: 10, tint: 10 },
      fitted: { ...style.fitted, contrast: 10 },
    })
    // The other looks are fitted to what the user makes of the photo now.
    expect(fittings(calls).at(-1)?.body).toMatchObject({ edit: { adjustments: { contrast: 10, tint: 10 } } })
  })

  it('changes the strength of a look from before styles were kept', async () => {
    const calls = api(
      edited({ settings: { ...UNEDITED, adjustments: { tint: 10, look: { name: 'mist', strength: 40 } } } }),
    )
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(checked(editor, m.look_mist())).toBe(true)
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('40')

    // Down to nothing and up again, the look is still there.
    act(() => strength(editor).focus())
    await user.keyboard('{Home}{ArrowRight}')
    expect(checked(editor, m.look_mist())).toBe(true)
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(savedEdit(calls)).toMatchObject({
      edit: { adjustments: { tint: 10, look: { name: 'mist', strength: 1 } } },
      style: { exact: true, strength: 1, own: { tint: 10 } },
    })
  })

  it('tries presets one after the other, each in the place of the last', async () => {
    const presets = [
      preset('1', { name: 'Bright', group: 'Travel', adjustments: { exposure: 1, contrast: 40 } }),
      preset('2', { name: 'Soft', group: 'Travel', adjustments: { contrast: -40 } }),
      preset('3', { name: 'Alone' }),
    ]
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { tint: 5 } } }), {
      'GET /api/presets': () => json(200, presets),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user, presets)
    await showCollection(user, editor, 'Travel')
    expect(within(editor).queryByRole('radio', { name: 'Alone' })).toBeNull()

    await user.click(look(editor, 'Bright'))
    await waitFor(() => expect(checked(editor, 'Bright')).toBe(true))
    await user.click(look(editor, 'Soft'))
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const { edit, style, steps } = savedEdit(calls)
    expect(edit.adjustments).toEqual({ exposure: 0.5, contrast: 7 })
    expect(style).toMatchObject({ name: 'Soft', adjustments: { contrast: -40 }, own: { tint: 5 } })
    expect(steps?.map(({ name }) => name)).toEqual(['Bright', 'Soft'])
    expect(fittings(calls).at(-1)?.body).toMatchObject({ looks: false, presetIds: ['1', '2'] })
  })

  it('fits many presets in parts', async () => {
    const presets = Array.from({ length: 51 }, (_, index) => preset(`${100 + index}`))
    const calls = api(null, { 'GET /api/presets': () => json(200, presets) })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user, presets)
    await showCollection(user, editor, m.edit_looks_ungrouped())
    await waitFor(() => expect(fittings(calls)).toHaveLength(3))
    expect(fittings(calls).at(-1)?.body).toMatchObject({ presetIds: ['150'] })
    await user.click(look(editor, 'Preset 150'))
    await waitFor(() => expect(checked(editor, 'Preset 150')).toBe(true))
  })

  it('lays a preset on exactly as it is when that is wanted, and fitted again', async () => {
    const presets = [preset('1')]
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { exposure: 0.2, contrast: 5 } } }), {
      'GET /api/presets': () => json(200, presets),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user, presets)
    await showCollection(user, editor, m.edit_looks_ungrouped())
    await user.click(look(editor, 'Preset 1'))
    act(() => strength(editor).focus())
    await user.keyboard('{Shift>}{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}{/Shift}')
    expect(wand(editor).getAttribute('aria-pressed')).toBe('true')
    await user.click(wand(editor))
    expect(wand(editor).getAttribute('aria-pressed')).toBe('false')
    expect(await screen.findByText(m.edit_look_unfitted())).toBeTruthy()
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('50')
    await user.click(wand(editor))
    expect(wand(editor).getAttribute('aria-pressed')).toBe('true')
    expect(await screen.findByText(m.edit_look_fitted())).toBeTruthy()
    await user.click(wand(editor))
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const { edit, style, steps } = savedEdit(calls)
    expect(edit.adjustments).toEqual({ exposure: 0.2, contrast: 22.5, saturation: -10 })
    expect(style).toMatchObject({ exact: true, strength: 50, fitted: { exposure: 0.2, contrast: 40, saturation: -20 } })
    expect(steps?.map((step) => step.style?.exact ?? false)).toEqual([false, false, true, false, true])
  })

  it('waits for a look that is being fitted, while the rest of the editor goes on', async () => {
    let answer: () => void = () => undefined
    const held = new Promise<void>((resolve) => {
      answer = resolve
    })
    const calls = api(null, {
      'POST /api/assets/a/fitted': async (call) => {
        await held
        return fitted(call)
      },
    })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    await user.click(look(editor, m.look_deep()))
    expect(within(editor).getByRole('status', { name: m.edit_look_fitting({ name: m.look_deep() }) })).toBeTruthy()
    expect(within(editor).queryByRole('slider', { name: m.edit_look_strength() })).toBeNull()
    await user.keyboard('r')
    answer()
    await waitFor(() => expect(strength(editor).getAttribute('aria-valuenow')).toBe('100'))
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(savedEdit(calls)).toMatchObject({
      edit: { quarterTurns: 1, adjustments: { exposure: 0.5, look: { name: 'deep', strength: 80 } } },
    })
  })

  it.each([
    ['without a connection', () => Promise.reject(new TypeError('Failed to fetch')), m.edit_looks_offline],
    ['while the photo is prepared', () => apiError(409, 'not_ready'), m.edit_looks_not_ready],
    ['when it never can be', () => apiError(409, 'rendition_unavailable'), m.edit_looks_not_fitted],
  ] as const)('says why it cannot fit %s, and lays looks on exactly', async (_, refuse, message) => {
    const calls = api(null, { 'POST /api/assets/a/fitted': refuse })
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(await within(editor).findByText(message())).toBeTruthy()
    expect(look(editor, m.look_auto()).getAttribute('aria-disabled')).toBe('true')

    await user.click(look(editor, m.look_deep()))
    expect(wand(editor).getAttribute('aria-pressed')).toBe('false')
    expect(wand(editor).getAttribute('aria-disabled')).toBe('true')
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(savedEdit(calls)).toMatchObject({
      edit: { adjustments: { look: { name: 'deep', strength: 100 } } },
      style: { exact: true, strength: 100 },
    })
  })

  it('leaves the values of a preset alone that is gone', async () => {
    const adjustments = { contrast: 40 }
    const style = { name: 'Gone', strength: 100, adjustments, fitted: adjustments }
    api(edited({ settings: { ...UNEDITED, adjustments }, style }))
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    expect(within(editor).getByText('Gone')).toBeTruthy()
    expect(wand(editor).getAttribute('aria-disabled')).toBe('true')
  })

  it('gives a pasted style its strength', async () => {
    const style = { strength: 30, own: { tint: 5 }, fitted: { tint: 5, exposure: 1 } }
    copyColour({ tint: 5, exposure: 0.3 }, style)
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openLooks(user)
    await user.keyboard('v')
    expect(checked(editor, m.look_auto())).toBe(true)
    expect(strength(editor).getAttribute('aria-valuenow')).toBe('30')
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(savedEdit(calls)).toMatchObject({ edit: { adjustments: { tint: 5, exposure: 0.3 } }, style })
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
    api(null, { 'GET /api/presets': () => apiError(500, 'internal') })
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
    expect(within(editor).getByRole('button', { name: m.edit_look_save() }).getAttribute('aria-disabled')).toBe('true')
  })
})
