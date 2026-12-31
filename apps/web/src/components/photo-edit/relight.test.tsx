import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Adjustments, AssetEdit, PhotoEdit } from '@/lib/api/schema.gen'
import { acting, slider } from '@/lib/base'
import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { addMask, openMasks, saved } from '@/test/editor-masks'
import { api, edited, editorEnvironment, fitted, openEditor, photo, save, type User } from '@/test/photo-editor'
import { detail } from '@/test/timeline'

editorEnvironment()
beforeEach(() => {
  forgetCopiedColour()
  vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
})

const LIGHT = 'GET /api/assets/a/sensor-light'
const ready = () => json(200, { state: 'ready', process: 1, rendering: {} })
const LATER = { state: 'ready', process: 2, rendering: {} }
const refused = () => json(200, { state: 'refused', reason: 'unlike' })

const [jpeg] = detail(photo).resources
const withRaw = { resources: [jpeg, { ...jpeg, id: 'a-raw', role: 'alternatePhoto' as const, cameraRaw: true }] }
const withEdit = (settings: Partial<PhotoEdit>, extra: Partial<AssetEdit> = {}) =>
  edited({ settings: { ...UNEDITED, ...settings }, ...extra })

/** A photo with a RAW, whose light is there from the start unless `light` says otherwise. */
const rawPhoto = (
  edit: AssetEdit | null = null,
  light: () => Response = ready,
  overrides: Parameters<typeof api>[1] = {},
) =>
  api(
    edit,
    {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 13 }),
      [LIGHT]: light,
      ...overrides,
    },
    withRaw,
  )

/** The light of a server that takes its time, until `make` is called. */
function slow(then = ready) {
  let isMade = false
  return { make: () => (isMade = true), light: () => (isMade ? then() : apiError(404, 'not_ready')) }
}

const openTab = async (user: User, name: string) => {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name }))
  return editor
}
/** Lets what was answered come through. */
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 50)))
const box = (editor: HTMLElement, name: string) => within(editor).getByRole('textbox', { name })
const amount = (editor: HTMLElement, name = m.edit_temperature()) => Number(box(editor, name).getAttribute('value'))
async function set(user: User, editor: HTMLElement, name: string, value: string) {
  await user.clear(box(editor, name))
  await user.type(box(editor, name), `${value}{Enter}`)
}
const undo = (user: User, editor: HTMLElement) =>
  user.click(within(editor).getByRole('button', { name: m.edit_undo() }))
const near = (value: number) => expect.closeTo(value, 6)

describe('an edit of a photo with a RAW', () => {
  it('starts from the light where it asks for another one, and only there', async () => {
    const calls = rawPhoto()
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await settle()
    await set(user, editor, m.edit_contrast(), '20')
    await set(user, editor, m.edit_exposure(), '1')
    await set(user, editor, m.edit_exposure(), '-1')

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, adjustments: { contrast: 20, exposure: -1 } })
    expect(steps?.map((step) => step.edit.raw)).toEqual([undefined, 1])
  })

  it('says that it does not where nothing asks for other light', async () => {
    const calls = rawPhoto()
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await settle()
    await set(user, editor, m.edit_contrast(), '20')
    expect((await saved(user, editor, calls)).edit).toMatchObject({ raw: 0, adjustments: { contrast: 20 } })
  })

  it('does for a mask alone, too', async () => {
    const calls = rawPhoto()
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await settle()
    await addMask(user, editor, m.edit_mask_circle())
    await set(user, editor, m.edit_temperature(), '30')
    const { edit } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, masks: [{ adjustments: { temperature: 30 } }] })
  })

  it('stays with the picture where it did before, until nothing asks for other light any more', async () => {
    const calls = rawPhoto(withEdit({ adjustments: { temperature: 60 } }))
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    expect(amount(editor)).toBe(60)
    await set(user, editor, m.edit_tint(), '10')
    await set(user, editor, m.edit_tint(), '0')
    await set(user, editor, m.edit_temperature(), '0')
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    await set(user, editor, m.edit_contrast(), '5')
    await user.click(within(editor).getByRole('tab', { name: m.edit_colour() }))
    await set(user, editor, m.edit_temperature(), '60')

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, adjustments: { temperature: 60, contrast: 5 } })
    expect(steps?.map((step) => step.edit.raw)).toEqual(
      steps?.map((_, index) => (index === steps.length - 1 ? 1 : undefined)),
    )
  })

  it.each([
    ['on an older server', 12, withRaw.resources, ready, undefined],
    ['without a RAW', 13, [jpeg], ready, 0],
    ['that is for a later version', 13, withRaw.resources, () => json(200, LATER), 0],
  ])('knows nothing of light %s', async (_, editing, resources, light, raw) => {
    const server = () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing })
    const calls = api(null, { 'GET /api/server': server, [LIGHT]: light }, { resources })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    await set(user, editor, m.edit_temperature(), '60')
    const { edit } = await saved(user, editor, calls)
    expect([edit.raw, edit.adjustments]).toEqual([raw, { temperature: 60 }])
  })
})

describe('light that comes while someone edits', () => {
  it('waits for the end of a drag, and is one step of its own that looks the same', async () => {
    const { make, light } = slow()
    const calls = rawPhoto(null, light)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    const thumb = within(editor).getByRole('slider', { name: m.edit_temperature() })
    act(() => thumb.focus())
    const asked = () => calls.filter(({ path }) => path === '/api/assets/a/sensor-light').length

    fireEvent.keyDown(thumb, { key: 'End', code: 'End' })
    expect(amount(editor)).toBe(100)
    make()
    const before = asked()
    await waitFor(() => expect(asked()).toBeGreaterThan(before))
    await settle()
    fireEvent.keyDown(thumb, { key: 'ArrowLeft', code: 'End' })
    expect(amount(editor)).toBe(99)
    fireEvent.keyUp(thumb, { key: 'End', code: 'End' })
    const carried = slider(1, 99)
    expect(amount(editor)).toBeCloseTo(carried, 0)

    // The same slider goes on from there, in a step of its own.
    fireEvent.keyDown(thumb, { key: 'ArrowLeft', code: 'ArrowLeft' })
    fireEvent.keyUp(thumb, { key: 'ArrowLeft', code: 'ArrowLeft' })
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.raw).toBe(1)
    expect(steps?.map((step) => [step.edit.raw, step.edit.adjustments?.temperature])).toEqual([
      [undefined, 99],
      [1, near(carried)],
      [1, edit.adjustments?.temperature],
    ])
  })

  it('makes one step of what was touched, which an undo takes back', async () => {
    const { make, light } = slow()
    const calls = rawPhoto(null, light)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await set(user, editor, m.edit_temperature(), '60')
    await set(user, editor, m.edit_tint(), '10')
    // Into the field whose number the light changes: what that shows must not be set again when it is left.
    await user.click(box(editor, m.edit_temperature()))
    make()
    const before = calls.length
    await waitFor(() => expect(calls.length).toBeGreaterThan(before))
    await settle()
    expect(amount(editor)).toBe(60)
    await user.tab()
    await waitFor(() => expect(amount(editor)).not.toBe(60))
    const carried = slider(1, 60)
    expect(amount(editor)).toBeCloseTo(carried, 0)
    expect(amount(editor, m.edit_tint())).toBe(10)

    await undo(user, editor)
    expect([amount(editor), amount(editor, m.edit_tint())]).toEqual([60, 10])
    await settle()
    // It does not come back by itself, and what is changed now stays with the picture.
    expect(amount(editor)).toBe(60)
    await undo(user, editor)
    expect([amount(editor), amount(editor, m.edit_tint())]).toEqual([60, 0])
    await user.click(within(editor).getByRole('button', { name: m.edit_redo() }))
    await user.click(within(editor).getByRole('button', { name: m.edit_redo() }))
    expect(amount(editor)).toBeCloseTo(carried, 0)

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, adjustments: { temperature: near(carried), tint: 10 } })
    expect(steps?.map((step) => step.edit.raw)).toEqual([undefined, undefined, 1])
  })

  it('is used at once where nothing it changes was touched', async () => {
    const { make, light } = slow()
    const calls = rawPhoto(null, light)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_light())
    await set(user, editor, m.edit_contrast(), '20')
    make()
    await waitFor(() =>
      expect(calls.filter(({ path }) => path === '/api/assets/a/sensor-light').length).toBeGreaterThan(1),
    )
    await settle()
    await user.click(within(editor).getByRole('tab', { name: m.edit_colour() }))
    await set(user, editor, m.edit_temperature(), '60')
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, adjustments: { temperature: 60, contrast: 20 } })
    expect(steps).toHaveLength(2)
  })

  it('leaves an edit from before with the picture', async () => {
    const { make, light } = slow()
    const calls = rawPhoto(withEdit({ adjustments: { temperature: 60 } }), light)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await set(user, editor, m.edit_tint(), '10')
    make()
    await waitFor(() =>
      expect(calls.filter(({ path }) => path === '/api/assets/a/sensor-light').length).toBeGreaterThan(1),
    )
    await settle()
    expect(amount(editor)).toBe(60)
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 0, adjustments: { temperature: 60, tint: 10 } })
    expect(steps).toHaveLength(1)
  })

  it('is not waited for to save, which leaves the edit with the picture that it showed', async () => {
    const calls = rawPhoto(null, slow().light)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await set(user, editor, m.edit_temperature(), '60')
    expect((await saved(user, editor, calls)).edit).toMatchObject({ raw: 0, adjustments: { temperature: 60 } })
  })
})

describe('light that is not to be had', () => {
  it('leaves everything with the picture when it is refused', async () => {
    const calls = rawPhoto(null, refused)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    await set(user, editor, m.edit_temperature(), '60')
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 0, adjustments: { temperature: 60 } })
    expect(steps).toHaveLength(1)
    expect(calls.filter(({ path }) => path === '/api/assets/a/sensor-light')).toHaveLength(1)
  })

  it('has an edit that started from it look the same without, in all of its steps', async () => {
    const { make, light } = slow(refused)
    const calls = rawPhoto(withEdit({ raw: 1, adjustments: { temperature: 60 } }), light)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    expect(amount(editor)).toBe(60)
    await set(user, editor, m.edit_tint(), '10')
    await user.tab()
    make()
    await waitFor(() => expect(amount(editor)).not.toBe(60))
    expect(amount(editor)).toBeCloseTo(acting(1, 60), 0)
    await undo(user, editor)
    expect(amount(editor)).toBeCloseTo(acting(1, 60), 0)
    await user.click(within(editor).getByRole('button', { name: m.edit_redo() }))

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 0, adjustments: { temperature: near(acting(1, 60)), tint: 10 } })
    expect(steps).toHaveLength(1)
  })

  it('is nothing to save when only that changed an edit', async () => {
    const calls = rawPhoto(withEdit({ raw: 1, adjustments: { temperature: 60 } }), refused)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await waitFor(() => expect(amount(editor)).toBeCloseTo(acting(1, 60), 0))
    await save(user, editor)
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(commandsIn(calls)).toEqual([])
  })

  it('leaves an edit that starts from it as it is while it does not come', async () => {
    const calls = rawPhoto(withEdit({ raw: 1, adjustments: { temperature: 60 } }), () =>
      apiError(404, 'rendition_unavailable'),
    )
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    await set(user, editor, m.edit_tint(), '10')
    const { edit } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, adjustments: { temperature: 60, tint: 10 } })
  })

  it('is asked for again once the server had an edit start from the picture after all', async () => {
    let edit: AssetEdit | null = null
    let light = ready
    const calls = rawPhoto(null, () => light(), {
      'GET /api/assets/a': () => json(200, detail(photo, { ...withRaw, edit })),
      'POST /api/commands': (call) => {
        const { command } = commandOf(call)
        // Its original was damaged since.
        if (command.type === 'setPhotoEdit') edit = withEdit({ adjustments: { temperature: acting(1, 60) } })
        light = refused
        return applied(call)
      },
      'GET /api/assets/a/preview': () => apiError(404, 'not_ready'),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    await set(user, editor, m.edit_temperature(), '60')
    expect((await saved(user, editor, calls)).edit.raw).toBe(1)
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())

    const again = await openTab(user, m.edit_colour())
    await settle()
    expect(amount(again)).toBeCloseTo(acting(1, 60), 0)
    await set(user, again, m.edit_tint(), '10')
    await save(user, again)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    expect(commandsIn(calls)[1]).toMatchObject({ edit: { raw: 0, adjustments: { tint: 10 } } })
    expect(calls.filter(({ path }) => path === '/api/assets/a/sensor-light')).toHaveLength(2)
  })
})

describe('what comes from elsewhere', () => {
  const warm: Adjustments = { temperature: 60, contrast: 5 }
  it.each([
    ['of the light on the light', 1, null, 1, 60],
    ['of a picture on the light', undefined, null, 1, slider(1, 60)],
    ['of the light on an edit that stays with the picture', 1, { tint: 5 }, 0, acting(1, 60)],
  ] as const)('does the same when it is a colour %s', async (_, raw, before, expected, temperature) => {
    const calls = rawPhoto(before && withEdit({ adjustments: before }))
    copyColour(warm, undefined, raw)
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    await user.keyboard('v')
    await waitFor(() => expect(amount(editor)).toBeCloseTo(temperature, 0))
    const { edit } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: expected, adjustments: { contrast: 5, temperature: near(temperature) } })
  })

  it('tells with which light copied settings go to many photos', async () => {
    const calls = rawPhoto(withEdit({ raw: 1, adjustments: warm }))
    const { user } = renderApp('/photos/a')
    await screen.findByRole('button', { name: m.action_edit() })
    await user.keyboard('c')
    await screen.findByText(m.colour_copied())
    await user.keyboard('v')
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({ type: 'adjustPhotos', raw: 1, adjustments: warm })
  })

  const preset = {
    id: 'p',
    name: 'Lamp',
    adjustments: { temperature: 80 },
    notes: [],
    createdAt: '2026-12-01T10:00:00Z',
  }

  it('fits a preset to the light, and lays it on exactly on the scale of the light', async () => {
    const calls = rawPhoto(null, ready, {
      'GET /api/presets': () => json(200, [preset]),
      'POST /api/assets/a/fitted': (call) => fitted(call),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_looks())
    await settle()
    await user.click(within(editor).getByRole('combobox', { name: m.edit_looks_collection() }))
    await user.click(await screen.findByRole('option', { name: m.edit_looks_ungrouped() }))
    await user.click(await within(editor).findByRole('radio', { name: 'Lamp' }))
    const fits = calls.filter(({ path }) => path === '/api/assets/a/fitted').map(({ body }) => body)
    expect(fits.at(-1)).toMatchObject({ edit: { raw: 1 }, presetIds: ['p'] })
    const wand = await within(editor).findByRole('button', { name: m.edit_look_fit() })
    await waitFor(() => expect(wand.getAttribute('aria-pressed')).toBe('true'))
    await user.click(wand)

    const { edit, style } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ raw: 1, adjustments: { temperature: near(slider(1, 80)) } })
    expect(style).toMatchObject({ adjustments: preset.adjustments, exact: true, strength: 100 })
  })

  it('keeps a preset on the scale of pictures', async () => {
    const calls = rawPhoto(withEdit({ raw: 1, adjustments: warm }), ready, {
      'POST /api/presets': () => json(201, preset),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_looks())
    await user.click(within(editor).getByRole('button', { name: m.edit_look_save() }))
    const dialog = await screen.findByRole('dialog', { name: m.preset_save_title() })
    await user.type(within(dialog).getByRole('textbox', { name: m.name() }), 'Lamp')
    await user.click(within(dialog).getByRole('switch', { name: m.preset_with_exposure() }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    await waitFor(() =>
      expect(calls.some(({ method, path }) => method === 'POST' && path === '/api/presets')).toBe(true),
    )
    const { body } = calls.find(({ method, path }) => method === 'POST' && path === '/api/presets') ?? {}
    expect(body).toMatchObject({ adjustments: { contrast: 5, temperature: near(acting(1, 60)) } })
  })

  it('goes back to a saved state as it was', async () => {
    const entry = (id: string, settings: Partial<PhotoEdit>) => ({
      id,
      createdAt: '2026-12-01T10:00:00Z',
      by: null,
      kind: 'edit',
      edit: { ...UNEDITED, ...settings },
      style: null,
      steps: [],
    })
    const old = entry('1', { adjustments: { temperature: 60 } })
    const calls = rawPhoto(withEdit({ adjustments: { contrast: 5 } }), ready, {
      'GET /api/assets/a/edits': () => json(200, { entries: [old, entry('2', { adjustments: { contrast: 5 } })] }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openTab(user, m.edit_colour())
    await settle()
    await user.keyboard('h')
    const states = await screen.findAllByRole('button', { name: new RegExp(m.edit_temperature()) })
    // What was changed after it names the temperature, too.
    await user.click(states[states.length - 1])
    await waitFor(() => expect(amount(editor)).toBe(60))
    expect((await saved(user, editor, calls)).edit).toMatchObject({ raw: 0, adjustments: { temperature: 60 } })
  })
})
