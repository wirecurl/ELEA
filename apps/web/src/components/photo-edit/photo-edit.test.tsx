import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { AssetEdit } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, commandsIn, empty, json } from '@/test/api'
import { renderApp } from '@/test/app'
import {
  api,
  edited,
  editorEnvironment,
  findEditor,
  openCrop,
  openEditor,
  photo,
  pixels,
  pressed,
  rendering,
  save,
  turned,
  type User,
  viewer,
} from '@/test/photo-editor'
import { detail } from '@/test/timeline'

import { HOLD_MS } from './use-peek'

editorEnvironment()

describe('the photo editor', () => {
  it('begins with the looks, which come before all other parts', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const tabs = within(await openEditor(user)).getAllByRole('tab')
    expect(tabs.map((tab) => tab.getAttribute('aria-label') ?? tab.textContent).slice(0, 4)).toEqual([
      m.edit_looks(),
      m.edit_crop(),
      m.edit_light(),
      m.edit_colour(),
    ])
    expect(tabs.map((tab) => tab.getAttribute('aria-selected')).indexOf('true')).toBe(0)
  })

  it('turns, mirrors, straightens and crops by keyboard, and saves what it shows', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))

    await user.keyboard('rm')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    within(editor).getByRole('slider', { name: m.edit_side_left() }).focus()
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{ArrowRight}')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 1780, height: 3000 }))
    within(editor).getByRole('slider', { name: m.edit_side_bottom() }).focus()
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}')
    within(editor).getByRole('slider', { name: m.edit_crop() }).focus()
    await user.keyboard('{ArrowDown}{ArrowDown}{ArrowLeft}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command).toMatchObject({ assetId: 'a', edit: { mirrored: true, straighten: 0 } })
    // Mirrored after the turn, which is a turn the other way of the mirrored file.
    expect(command.edit.quarterTurns).toBe(3)
    const { left, top, width, height } = command.edit.crop
    expect([left, top, width, height].map((part) => part.toFixed(4))).toEqual(['0.1000', '0.0200', '0.8900', '0.9000'])
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(await screen.findByText(m.edit_saved())).toBeTruthy()
  })

  it('takes a saved edit back with one command', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('r')
    await save(user, editor)

    await user.click(await screen.findByRole('button', { name: m.action_undo() }))

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    const set = calls.find((call) => call.path === '/api/commands')
    expect(commandsIn(calls)[1]).toEqual({ type: 'undoPhotoEdit', commandId: commandOf(set).id })
    // The keys are the viewer's again.
    await user.keyboard('r')
    await waitFor(() => expect(commandsIn(calls)[2]).toEqual({ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }))
  })

  it('straightens to the number typed, within its limits', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    const number = within(editor).getByRole('textbox', { name: m.edit_straighten() })

    await user.clear(number)
    await user.type(number, '-7.5{Enter}')
    // The letters typed into the field are not shortcuts.
    await user.type(number, 'r{Tab}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({ edit: { mirrored: false, quarterTurns: 0, straighten: -7.5 } })
  })

  it('tilts the photo as it is seen with sliders behind a button, and narrows the crop to what it leaves', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    const { findByRole, getByRole, queryByRole } = within(editor)
    await user.keyboard('r')
    expect(queryByRole('slider', { name: m.edit_perspective_vertical() })).toBeNull()
    await user.click(getByRole('button', { name: m.edit_perspective() }))
    const vertical = await findByRole('textbox', { name: m.edit_perspective_vertical() })
    await user.clear(vertical)
    await user.type(vertical, '40{Enter}')
    getByRole('slider', { name: m.edit_perspective_horizontal() }).focus()
    await user.keyboard('{ArrowLeft}{ArrowLeft}')
    const narrowed = pixels(editor)
    expect(narrowed).not.toBe(m.info_pixels({ width: 2000, height: 3000 }))
    // Turned further, the photo shows them the other way round.
    await user.keyboard('r')
    expect(vertical).toHaveProperty('value', '-2')
    await user.click(getByRole('button', { name: m.edit_undo() }))
    expect(pixels(editor)).toBe(narrowed)
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command.edit).toMatchObject({ quarterTurns: 1, perspective: { vertical: 2, horizontal: 40 } })
    expect(command.edit.crop.width).toBeLessThan(0.95)
    expect(command.steps?.map(({ edit }) => edit.perspective)).toEqual([
      undefined,
      { horizontal: 40 },
      { vertical: 2, horizontal: 40 },
      { vertical: 2, horizontal: 40 },
      { vertical: 2, horizontal: 40 },
    ])
  })

  it('takes a perspective away with zero, and says so to the server', async () => {
    const perspective = { vertical: 30 }
    const calls = api(
      edited({ settings: { ...turned, crop: { left: 0.2, top: 0.2, width: 0.5, height: 0.5 }, perspective } }),
    )
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_perspective() }))
    ;(await within(editor).findByRole('slider', { name: m.edit_perspective_horizontal() })).focus()
    await user.keyboard('{Delete}')
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({
      edit: { quarterTurns: 1, perspective: {}, masks: [], retouch: [], eyes: [] },
    })
    const [command] = commandsIn(calls)
    expect(command?.type === 'setPhotoEdit' && command.edit.perspective).toEqual({})
  })

  it('asks to load the page again for an edit with something it does not know', async () => {
    const reload = vi.spyOn(window.location, 'reload').mockImplementation(() => {})
    api(edited({ settings: Object.assign({ lens: 3 }, turned) }))
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('e')
    const editor = await findEditor()
    expect(await within(editor).findByText(m.edit_unknown())).toBeTruthy()
    expect(within(editor).getByRole('button', { name: m.ui_save() }).hasAttribute('disabled')).toBe(true)
    await user.click(within(editor).getByRole('button', { name: m.edit_unknown_reload() }))
    expect(reload).toHaveBeenCalledOnce()
  })

  it('crops to a ratio, upright or across', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    expect(pressed(editor, m.edit_ratio_free())).toBe('true')
    expect(within(editor).getByRole('button', { name: m.edit_upright() }).hasAttribute('disabled')).toBe(true)

    await user.click(within(editor).getByRole('button', { name: '4:3' }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2667, height: 2000 }))
    expect(pressed(editor, m.edit_across())).toBe('true')

    await user.click(within(editor).getByRole('button', { name: m.edit_upright() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 1500, height: 2000 }))

    await user.click(within(editor).getByRole('button', { name: m.edit_ratio_square() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 2000 }))

    await user.click(within(editor).getByRole('button', { name: m.edit_ratio_free() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
  })

  it('does not offer ratios the photo is too small for', async () => {
    api(null, {}, { width: 100, height: 80, resources: [] })
    const { user } = renderApp('/photos/a')
    vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(100)
    vi.spyOn(HTMLImageElement.prototype, 'naturalHeight', 'get').mockReturnValue(80)
    const editor = await openCrop(user)

    expect(within(editor).getByRole('button', { name: '16:9' }).hasAttribute('disabled')).toBe(true)
    expect(within(editor).getByRole('button', { name: '4:3' }).hasAttribute('disabled')).toBe(false)
  })

  it('drags sides and corners with the pointer, and gives back what was lost at an edge', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    const crop = within(editor).getByRole('slider', { name: m.edit_crop() })
    const right = within(editor).getByRole('slider', { name: m.edit_side_right() })
    // A photo of 3000 × 2000 pixels in 1000 × 800 less the margins.
    const scale = (1000 - 56) / 3000

    fireEvent.pointerDown(right, { pointerId: 1, button: 0, clientX: 900, clientY: 300 })
    fireEvent.pointerMove(right, { pointerId: 2, clientX: 0, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900 - 1000 * scale, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 2000 }))
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900 + 500 * scale, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900 - 1500 * scale, clientY: 300 })
    fireEvent.lostPointerCapture(right, { pointerId: 1 })
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 1500, height: 2000 }))

    fireEvent.pointerDown(crop, { pointerId: 3, button: 0, clientX: 100, clientY: 100 })
    fireEvent.pointerMove(crop, { pointerId: 3, clientX: 900, clientY: 100 })
    expect(crop.getAttribute('aria-valuetext')).toBe(m.edit_crop_position({ left: 50, top: 0 }))
  })

  it('starts from the saved edit, and saves nothing when it stays', async () => {
    const calls = api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))

    await user.keyboard('rrrr')
    await save(user, editor)

    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(commandsIn(calls)).toEqual([])
  })

  it('saves an edit again that could not be drawn', async () => {
    const calls = api(edited({ state: 'failed', rendering: null }))
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)

    await save(user, editor)

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        {
          type: 'setPhotoEdit',
          assetId: 'a',
          edit: { ...turned, perspective: {}, masks: [], retouch: [], eyes: [] },
          steps: [{ edit: turned }],
        },
      ]),
    )
  })

  it('puts everything back with reset, and asks before changes are lost', async () => {
    const calls = api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)

    const more = within(editor).getByRole('button', { name: m.menu_more() })
    await user.click(more)
    await user.click(await screen.findByRole('menuitem', { name: m.info_edit_reset() }))
    await waitFor(() => expect(document.activeElement).toBe(more))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    const cancel = () => user.click(within(editor).getByRole('button', { name: m.ui_cancel() }))
    await cancel()
    const question = await screen.findByRole('alertdialog', { name: m.edit_discard_title() })
    await user.click(within(question).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    await cancel()
    await user.click(await screen.findByRole('button', { name: m.edit_discard() }))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(commandsIn(calls)).toEqual([])

    const again = await openEditor(user)
    expect(pixels(again)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    await user.click(within(again).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.info_edit_reset() }))
    await save(user, again)
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        {
          type: 'setPhotoEdit',
          assetId: 'a',
          edit: { ...UNEDITED, perspective: {}, masks: [], retouch: [], eyes: [] },
          steps: [{ edit: UNEDITED }],
        },
      ]),
    )
    expect(await screen.findByText(m.edit_reset_done())).toBeTruthy()
  })

  it('changes light and colour with sliders and numbers, step by step', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_light() }))
    // Several presses in a row are one step.
    ;(await findByRole('slider', { name: m.edit_contrast() })).focus()
    await user.keyboard('{ArrowRight}{ArrowRight}{Shift>}{ArrowRight}{/Shift}')
    const exposure = getByRole('textbox', { name: m.edit_exposure() })
    await user.clear(exposure)
    await user.type(exposure, '0.35{Enter}')
    expect(getByRole('slider', { name: m.edit_exposure() }).getAttribute('aria-valuenow')).toBe('0.35')

    await user.click(getByRole('tab', { name: m.edit_colour() }))
    await user.click(await findByRole('button', { name: m.edit_ranges() }))
    await user.click(await findByRole('button', { name: m.edit_range_blue() }))
    getByRole('slider', { name: m.edit_luminance() }).focus()
    await user.keyboard('{Shift>}{ArrowLeft}{/Shift}')
    await user.click(getByRole('tab', { name: m.edit_light() }))
    // Back to neutral, which is not saved.
    ;(await findByRole('slider', { name: m.edit_contrast() })).focus()
    await user.keyboard('{Delete}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    const blue = { ranges: { blue: { luminance: -10 } } }
    expect(command.steps?.map(({ edit }) => edit.adjustments)).toEqual([
      { contrast: 12 },
      { contrast: 12, exposure: 0.35, process: 2 },
      { contrast: 12, exposure: 0.35, process: 2, ...blue },
      { exposure: 0.35, process: 2, ...blue },
    ])
    expect(command.edit).toEqual({
      ...UNEDITED,
      perspective: {},
      masks: [],
      retouch: [],
      eyes: [],
      adjustments: { exposure: 0.35, process: 2, ...blue },
    })
  })

  it('changes detail and the vignette, whose shape waits for it behind a button', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole, queryByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_detail() }))
    ;(await findByRole('slider', { name: m.edit_texture() })).focus()
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    expect(queryByRole('slider', { name: m.edit_vignette_feather() })).toBeNull()
    await user.click(getByRole('button', { name: m.edit_vignette_shape() }))
    const feather = await findByRole('textbox', { name: m.edit_vignette_feather() })
    expect(feather.hasAttribute('disabled')).toBe(true)
    const vignette = getByRole('textbox', { name: m.edit_vignette() })
    await user.clear(vignette)
    await user.type(vignette, '-40{Enter}')
    await user.clear(feather)
    await user.type(feather, '80{Enter}')
    expect(getByRole('slider', { name: m.edit_vignette_feather() }).getAttribute('aria-valuenow')).toBe('80')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command.steps?.map(({ edit }) => edit.adjustments)).toEqual([
      { texture: 10 },
      { texture: 10, vignette: { amount: -40 } },
      { texture: 10, vignette: { amount: -40, feather: 80 } },
    ])
  })

  it('sharpens and takes noise away, with the radius behind a button and one step for each', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole, getByText, queryByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_detail() }))
    const sharpness = await findByRole('textbox', { name: m.edit_sharpness() })
    expect(queryByRole('slider', { name: m.edit_sharpness_radius() })).toBeNull()
    await user.click(getByRole('button', { name: m.edit_sharpness_shape() }))
    const radius = await findByRole('textbox', { name: m.edit_sharpness_radius() })
    expect(radius.hasAttribute('disabled')).toBe(true)
    await user.clear(sharpness)
    await user.type(sharpness, '40{Enter}')
    await user.clear(radius)
    await user.type(radius, '9{Enter}')
    expect(getByRole('slider', { name: m.edit_sharpness_radius() }).getAttribute('aria-valuenow')).toBe('3')
    for (const name of [m.edit_noise(), m.edit_noise_colour()]) {
      getByRole('slider', { name }).focus()
      await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    }
    await user.dblClick(getByText(m.edit_noise()))
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    const sharp = { sharpness: { amount: 40, radius: 3 } }
    expect(command.steps?.map(({ edit }) => edit.adjustments)).toEqual([
      { sharpness: { amount: 40 } },
      sharp,
      { ...sharp, noise: 10 },
      { ...sharp, noise: 10, colorNoise: 10 },
      { ...sharp, colorNoise: 10 },
    ])
  })

  it('has no sharpness and noise with a server that does not know them, but keeps those of the photo', async () => {
    const adjustments = { noise: 20, sharpness: { amount: 30 } }
    const calls = api(edited({ settings: { ...UNEDITED, adjustments } }), {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 5 }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole, queryByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_detail() }))
    ;(await findByRole('slider', { name: m.edit_texture() })).focus()
    for (const name of [m.edit_sharpness(), m.edit_noise(), m.edit_noise_colour()])
      expect(queryByRole('slider', { name })).toBeNull()
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({ edit: { adjustments: { ...adjustments, texture: 10 } } })
  })

  it('changes the grain, whose size waits for it behind a button', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole, queryByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_detail() }))
    const grain = await findByRole('textbox', { name: m.edit_grain() })
    expect(queryByRole('slider', { name: m.edit_grain_size() })).toBeNull()
    await user.click(getByRole('button', { name: m.edit_grain_shape() }))
    const size = await findByRole('textbox', { name: m.edit_grain_size() })
    expect(size.hasAttribute('disabled')).toBe(true)
    await user.clear(grain)
    await user.type(grain, '30{Enter}')
    await user.clear(size)
    await user.type(size, '60{Enter}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command.steps?.map(({ edit }) => edit.adjustments)).toEqual([
      { grain: { amount: 30 } },
      { grain: { amount: 30, size: 60 } },
    ])
  })

  it('goes back and forth between the steps', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const undo = within(editor).getByRole('button', { name: m.edit_undo() })
    const redo = within(editor).getByRole('button', { name: m.edit_redo() })
    expect([undo.getAttribute('aria-disabled'), redo.getAttribute('aria-disabled')]).toEqual(['true', 'true'])

    await user.keyboard('rrr{Control>}zz{/Control}')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    await user.click(redo)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    await user.click(undo)
    await user.keyboard('m')
    expect(redo.getAttribute('aria-disabled')).toBe('true')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    const turns = command.steps?.map(({ edit }) => [edit.quarterTurns, edit.mirrored])
    // What was undone stays among the steps, and so does the way back.
    expect(turns).toEqual([
      [1, false],
      [2, false],
      [3, false],
      [1, false],
      [3, true],
    ])
  })

  it('bends the tone curve by keyboard', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_light() }))
    await user.click(await findByRole('button', { name: m.edit_curve() }))
    await user.click(await findByRole('button', { name: m.edit_curve_red() }))
    await user.click(getByRole('button', { name: m.edit_curve_add() }))
    act(() => getByRole('slider', { name: m.edit_curve_point({ number: 2 }) }).focus())
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}{ArrowLeft}')
    act(() => getByRole('slider', { name: m.edit_curve_point({ number: 1 }) }).focus())
    // The first point is one of the ends and stays, but may rise.
    await user.keyboard('{Delete}{ArrowUp}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({
      edit: {
        adjustments: {
          curves: {
            red: [
              { x: 0, y: 1 },
              { x: 127, y: 138 },
              { x: 255, y: 255 },
            ],
          },
        },
      },
    })
  })

  it('says when the look of a photo cannot be drawn', async () => {
    const look = { name: 'Bought', lut: '0'.repeat(64), strength: 100 }
    api(edited({ settings: { ...UNEDITED, adjustments: { look } } }))
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('e')
    const editor = await findEditor()
    fireEvent.load(editor.querySelector('img') ?? editor)

    expect(await within(editor).findByText(m.edit_look_missing())).toBeTruthy()
  })

  it('stays open with the changes when saving fails', async () => {
    api(null, { 'POST /api/commands': () => apiError(400, 'invalid_edit') })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('r')

    await save(user, editor)

    expect(await screen.findByText(m.error_invalid_edit())).toBeTruthy()
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
  })

  it('says when there is no preview to edit', async () => {
    api()
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('e')
    const editor = await findEditor()
    fireEvent.error(editor.querySelector('img') ?? editor)

    expect(await within(editor).findByText(m.viewer_preview_unavailable())).toBeTruthy()
    expect(within(editor).getByRole('button', { name: m.ui_save() }).hasAttribute('disabled')).toBe(true)
  })

  it('switches to the original with its button or O, and shows it for as long as either is held', async () => {
    api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    const compare = within(editor).getByRole('button', { name: m.edit_compare() })
    const crop = () => within(editor).queryByRole('slider', { name: m.edit_crop() })
    const held = () => act(() => new Promise((resolve) => setTimeout(resolve, HOLD_MS)))

    await user.click(compare)
    expect(crop()).toBeNull()
    expect(within(editor).getAllByRole('status')[0]?.textContent).toBe(m.viewer_original())
    await user.click(compare)
    expect(crop()).toBeTruthy()

    await user.pointer({ keys: '[MouseLeft>]', target: compare })
    await held()
    expect(crop()).toBeNull()
    await user.pointer({ keys: '[/MouseLeft]', target: compare })
    expect(crop()).toBeTruthy()

    compare.focus()
    await user.keyboard('{ >}')
    await held()
    expect(crop()).toBeNull()
    await user.keyboard('{/ }')
    expect(crop()).toBeTruthy()
    // A screen reader clicks without pressing.
    act(() => compare.click())
    expect(crop()).toBeNull()
    act(() => compare.click())
    expect(crop()).toBeTruthy()

    await user.keyboard('o')
    expect(crop()).toBeNull()
    await user.keyboard('o')
    expect(crop()).toBeTruthy()
    await user.keyboard('{o>}')
    await held()
    expect(crop()).toBeNull()
    await user.keyboard('{/o}')
    expect(crop()).toBeTruthy()
  })

  it('shows what is changed while the original does', async () => {
    api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    await user.keyboard('o')
    expect(within(editor).queryByRole('slider', { name: m.edit_crop() })).toBeNull()
    await user.keyboard('r')
    expect(within(editor).getByRole('slider', { name: m.edit_crop() })).toBeTruthy()
  })
})

describe('an edited photo in the viewer', () => {
  /** Opens the files behind the button for more, and gives their menu. */
  const openDownload = async (user: User, name: string) => {
    await user.click(await within(await viewer()).findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name }))
    await waitFor(() => expect(screen.getAllByRole('menu')).toHaveLength(2))
    return screen.getAllByRole('menu')[1] ?? document.body
  }

  it('offers the edited picture and the originals to download, each by its name', async () => {
    api(edited())
    const { user } = renderApp('/photos/a')
    const menu = await openDownload(user, m.viewer_download_menu())
    expect(within(menu).getByText(m.viewer_download_originals())).toBeTruthy()
    const targets = within(menu)
      .getAllByRole('menuitem')
      .map((item) => [item.textContent, item.getAttribute('href')])
    expect(targets).toEqual([
      [m.viewer_download_edited(), '/api/assets/a/resources/a-edited/original'],
      ['a.jpg', '/api/assets/a/resources/a-r/original'],
    ])
  })

  it.each([
    ['pending', m.viewer_edit_pending(), m.info_edit_pending()],
    ['failed', m.viewer_edit_failed(), m.info_edit_failed()],
  ] as const)('says that an edit is %s', async (state, badge, text) => {
    api(edited({ state, rendering: null }))
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()

    expect(within(dialog).getByText(badge)).toBeTruthy()
    await user.keyboard('i')
    expect(await screen.findByText(text)).toBeTruthy()
    // Nothing is drawn yet, so there is only the original to download.
    await user.click(within(dialog).getByRole('button', { name: m.menu_more() }))
    expect((await screen.findByRole('menuitem', { name: m.viewer_download() })).getAttribute('href')).toBe(
      '/api/assets/a/resources/a-r/original',
    )
  })

  it('goes back to the original from its details, and leaves the keys to the viewer', async () => {
    let edit: AssetEdit | null = edited()
    const calls = api(null, {
      'GET /api/assets/a': () => json(200, detail(photo, { edit })),
      'POST /api/commands': (call) => {
        edit = null
        return applied(call)
      },
    })
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('i')
    expect(await screen.findByText(m.info_edit_ready())).toBeTruthy()
    const size = [m.info_pixels({ width: 2000, height: 3000 }), formatBytes(rendering.size)].join(' · ')
    expect(screen.getByText(size)).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.info_edit_reset() }))

    await waitFor(() => expect(screen.queryByText(m.info_edit_ready())).toBeNull())
    expect(commandsIn(calls)).toEqual([{ type: 'resetPhotoEdit', assetIds: ['a'] }])
    await user.keyboard('{Shift>}R{/Shift}')
    await waitFor(() => expect(commandsIn(calls)[1]).toEqual({ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 3 }))
  })

  it('leaves videos as they are', async () => {
    const calls = api(null, { 'GET /api/assets/v/video?codecs=': () => empty() })
    const { user } = renderApp('/photos/v')
    const dialog = await screen.findByRole('dialog')
    await within(dialog).findByRole('button', { name: m.action_trash() })

    await user.keyboard('er')

    expect(within(dialog).queryByRole('button', { name: m.action_edit() })).toBeNull()
    expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull()
    expect(commandsIn(calls)).toEqual([])
  })
})

describe('turning photos of the grid', () => {
  const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body
  const select = (user: User, id: string) =>
    user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  const ready = async () => {
    const rendered = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
    return rendered
  }

  it('turns the photos of a selection and leaves its videos out', async () => {
    const calls = api()
    const { user } = await ready()
    await select(user, 'a')
    await select(user, 'v')
    const bar = await screen.findByRole('toolbar', { name: m.selection_label() })

    await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.action_edit() }))
    // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
    fireEvent.click(await screen.findByRole('menuitem', { name: m.action_turn_left() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 3 }]))
    expect(await screen.findByText(m.edit_turned({ count: 1, shown: '1' }))).toBeTruthy()

    await user.keyboard('r')
    await waitFor(() => expect(commandsIn(calls)[1]).toEqual({ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }))
  })

  it('says that videos are not turned when there is nothing else', async () => {
    const calls = api()
    const { user } = await ready()
    await select(user, 'v')
    await screen.findByRole('toolbar', { name: m.selection_label() })

    await user.keyboard('r')
    expect(await screen.findByText(m.turn_only_photos())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('edits and turns from the menu of a photo, which a video lacks', async () => {
    const calls = api()
    const { user } = await ready()
    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await screen.findByRole('menuitem', { name: m.action_edit() }))
    fireEvent.click(await screen.findByRole('menuitem', { name: m.action_turn_right() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }]))

    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.pointer({ keys: '[MouseRight]', target: tile('v') })
    const menu = await screen.findByRole('menu')
    expect(within(menu).queryByRole('menuitem', { name: m.action_edit() })).toBeNull()
    await user.keyboard('{Escape}')

    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await screen.findByRole('menuitem', { name: m.action_edit() }))
    fireEvent.click(await screen.findByRole('menuitem', { name: m.menu_editor() }))
    expect(await findEditor()).toBeTruthy()
  })
})
