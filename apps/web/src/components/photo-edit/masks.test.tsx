import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'
import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { MAX_MASKS } from '@/lib/masks'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { type ApiCall, commandsIn } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, openEditor, pressed, save, type User } from '@/test/photo-editor'

editorEnvironment()
beforeEach(() => forgetCopiedColour())

const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] }, adjustments: { exposure: -1 } }
const round: Mask = { circle: { centre: [0.5, 0.3], radii: [0.2, 0.1], feather: 50 } }
const brushed: Mask = {
  strokes: [{ radius: 0.05, softness: 50, points: [[0.5, 0.3]] }],
  adjustments: { exposure: 1 },
}
const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })

async function openMasks(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_masks() }))
  await within(editor).findByRole('button', { name: m.edit_mask_add() })
  return editor
}

async function add(user: User, editor: HTMLElement, kind: string) {
  await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
  await user.click(await screen.findByRole('menuitem', { name: kind }))
}

async function choose(user: User, chosen: HTMLElement, entry: string | RegExp) {
  await user.click(within(chosen).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: entry }))
}

const GRADIENT = m.edit_mask_gradient()
const CIRCLE = m.edit_mask_circle()
const named = (kind: string, number: number) => m.edit_mask_name({ kind, number })
const settingsFor = (editor: HTMLElement, name: string) => within(editor).getByRole('region', { name })
const entries = (editor: HTMLElement) => {
  const list = within(editor).queryByRole('list', { name: m.edit_masks() })
  return list ? within(list).getAllByRole('button') : []
}
const names = (editor: HTMLElement) => entries(editor).map(({ textContent }) => textContent)
const current = (editor: HTMLElement) =>
  entries(editor).find((entry) => entry.hasAttribute('aria-current'))?.textContent
const handle = (editor: HTMLElement, name: string) => within(editor).getByRole('slider', { name })

/** What was saved last. */
async function saved(user: User, editor: HTMLElement, calls: ApiCall[]) {
  await save(user, editor)
  await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
  const [command] = commandsIn(calls)
  if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
  return command
}

describe('masks in the editor', () => {
  it('are added in the middle of the photo, changed and saved step by step', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    expect(within(editor).getByText(m.edit_masks_empty())).toBeTruthy()

    await add(user, editor, CIRCLE)
    expect(current(editor)).toBe(named(CIRCLE, 1))
    expect(pressed(editor, m.edit_mask_area())).toBe('true')
    const chosen = settingsFor(editor, named(CIRCLE, 1))
    within(chosen).getByRole('slider', { name: m.edit_mask_feather() }).focus()
    await user.keyboard('{ArrowRight}')
    expect(pressed(editor, m.edit_mask_area())).toBe('true')
    within(chosen).getByRole('slider', { name: m.edit_shadows() }).focus()
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{ArrowRight}')
    // The red of the area would hide what changes.
    expect(pressed(editor, m.edit_mask_area())).toBe('false')
    await user.click(within(chosen).getByRole('button', { name: m.edit_mask_invert() }))

    const { edit, steps } = await saved(user, editor, calls)
    const circle = { centre: [0.5, 1 / 3], radii: [1 / 6, 1 / 6], feather: 51 }
    expect(edit.adjustments).toBeUndefined()
    expect(edit.masks).toEqual([{ circle, inverted: true, adjustments: { shadows: 11 } }])
    expect(steps?.map((step) => step.edit.masks)).toEqual([
      [{ circle: { ...circle, feather: 50 } }],
      [{ circle }],
      [{ circle, adjustments: { shadows: 11 } }],
      edit.masks,
    ])
  })

  it('take both ends of a brightness range, and all of it is none', async () => {
    const calls = api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const chosen = settingsFor(editor, named(GRADIENT, 1))
    const [low, high] = within(chosen).getAllByRole('slider', { name: m.edit_mask_brightness() })
    expect([low, high].map((thumb) => thumb.getAttribute('aria-valuetext'))).toEqual([
      m.edit_mask_brightness_from({ value: 0 }),
      m.edit_mask_brightness_to({ value: 100 }),
    ])
    act(() => high.focus())
    await user.keyboard('{Shift>}{ArrowLeft}{/Shift}')
    expect(names(editor)).toEqual([`${named(GRADIENT, 1)}${m.edit_mask_dark()}`])
    act(() => low.focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    expect(names(editor)).toEqual([`${named(GRADIENT, 1)}${m.edit_mask_medium()}`])
    await user.keyboard('{Delete}')
    expect(names(editor)).toEqual([named(GRADIENT, 1)])
    act(() => low.focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')

    expect((await saved(user, editor, calls)).edit.masks).toEqual([{ ...line, brightness: { low: 10, high: 100 } }])
  })

  it('are chosen in a list, copied and deleted, also by key', async () => {
    const calls = api(withMasks(line, round))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    expect(names(editor)).toEqual([named(GRADIENT, 1), named(CIRCLE, 1)])
    expect(current(editor)).toBe(named(GRADIENT, 1))

    await choose(user, settingsFor(editor, named(GRADIENT, 1)), m.edit_mask_duplicate())
    expect(names(editor)).toEqual([named(GRADIENT, 1), named(CIRCLE, 1), named(GRADIENT, 2)])
    expect(current(editor)).toBe(named(GRADIENT, 2))
    await user.click(entries(editor)[1])
    await choose(user, settingsFor(editor, named(CIRCLE, 1)), new RegExp(`^${m.edit_mask_delete()}`))
    expect(names(editor)).toEqual([named(GRADIENT, 1), named(GRADIENT, 2)])
    expect(current(editor)).toBe(named(GRADIENT, 1))
    // On a slider the key sets that back instead.
    within(editor).getByRole('slider', { name: m.edit_exposure() }).focus()
    await user.keyboard('{Delete}')
    expect(names(editor)).toHaveLength(2)
    handle(editor, m.edit_mask_move()).focus()
    await user.keyboard('{Delete}')
    expect(names(editor)).toEqual([named(GRADIENT, 1)])

    expect((await saved(user, editor, calls)).edit.masks).toEqual([line])
  })

  it('are no more than a photo may have', async () => {
    api(withMasks(...Array.from({ length: MAX_MASKS }, () => line)))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
    const entry = await screen.findByRole('menuitem', { name: new RegExp(`^${CIRCLE}`) })
    expect(entry.getAttribute('aria-disabled')).toBe('true')
    expect(within(entry).getByText(m.edit_masks_most({ count: MAX_MASKS }))).toBeTruthy()
  })

  it('are moved, turned and resized with the arrow keys', async () => {
    const calls = api(withMasks(round))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    act(() => handle(editor, m.edit_mask_move()).focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{ArrowDown}')
    act(() => handle(editor, m.edit_mask_right()).focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    act(() => handle(editor, m.edit_mask_turn()).focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{ArrowLeft}')
    expect(handle(editor, m.edit_mask_turn()).getAttribute('aria-valuetext')).toBe(m.edit_mask_degrees({ degrees: 14 }))
    // The arrows of the handle are not those of the photo.
    expect(entries(editor)).toHaveLength(1)

    const [{ circle }] = (await saved(user, editor, calls)).edit.masks ?? []
    expect(circle?.centre[0]).toBeCloseTo(0.6)
    expect(circle?.centre[1]).toBeCloseTo(0.31)
    expect(circle?.radii[0]).toBeCloseTo(0.3)
    expect(circle).toMatchObject({ radii: [expect.any(Number), 0.1], angle: 14, feather: 50 })
  })

  it('are dragged with the pointer in one step, and show their area meanwhile', async () => {
    const calls = api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const end = handle(editor, m.edit_mask_to())
    // The photo of 3000 × 2000 pixels in 1000 × 800 less the margins.
    const scale = Number.parseFloat(end.style.left) / 0.5
    const canvases = () => editor.querySelectorAll('canvas.text-mask').length
    expect(canvases()).toBe(0)

    fireEvent.pointerDown(end, { pointerId: 1, button: 0, clientX: 400, clientY: 300 })
    expect(canvases()).toBe(1)
    fireEvent.pointerMove(end, { pointerId: 2, clientX: 0, clientY: 0 })
    fireEvent.pointerMove(end, { pointerId: 1, clientX: 400 + 0.1 * scale, clientY: 300 })
    fireEvent.pointerMove(end, { pointerId: 1, clientX: 400 + 0.1 * scale, clientY: 300 + 0.1 * scale })
    fireEvent.pointerUp(end, { pointerId: 1 })
    fireEvent.lostPointerCapture(end, { pointerId: 1 })
    expect(canvases()).toBe(0)

    const { edit, steps } = await saved(user, editor, calls)
    expect(steps).toHaveLength(1)
    const { from, to } = edit.masks?.[0].gradient ?? { from: [], to: [] }
    expect(from).toEqual([0.5, 0.1])
    expect(to.map((value) => value.toFixed(4))).toEqual(['0.6000', '0.5000'])
  })

  it('stay when a photo is given other light and colour, and go with a reset', async () => {
    const calls = api(withMasks(line, brushed))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    copyColour({ contrast: 20 })
    await user.keyboard('{Control>}v{/Control}')
    expect(names(editor)).toHaveLength(2)
    await user.click(within(editor).getAllByRole('button', { name: m.menu_more() })[0])
    await user.click(await screen.findByRole('menuitem', { name: m.info_edit_reset() }))
    expect(names(editor)).toEqual([])
    await user.keyboard('{Control>}z{/Control}')
    expect(names(editor)).toHaveLength(2)

    const { edit } = await saved(user, editor, calls)
    expect(edit).toMatchObject({ adjustments: { contrast: 20 }, masks: [line, brushed] })
  })

  it('made with a brush are listed and changed, but have no handles', async () => {
    const calls = api(withMasks(brushed))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    expect(names(editor)).toEqual([named(m.edit_mask_brush(), 1)])
    expect(within(editor).queryByRole('slider', { name: m.edit_mask_move() })).toBeNull()
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_invert() }))
    expect((await saved(user, editor, calls)).edit.masks).toEqual([{ ...brushed, inverted: true }])
  })

  it('taken away are gone on the server too', async () => {
    const calls = api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await choose(user, settingsFor(editor, named(GRADIENT, 1)), new RegExp(`^${m.edit_mask_delete()}`))
    // The keys go on working without the buttons and handles of the mask.
    await user.keyboard('{Control>}z{/Control}')
    expect(names(editor)).toHaveLength(1)
    act(() => handle(editor, m.edit_mask_from()).focus())
    await user.keyboard('{Delete}{Control>}z{/Control}{Control>}y{/Control}')
    expect(names(editor)).toHaveLength(0)
    // An edit without the field is one of an app that does not know masks.
    expect((await saved(user, editor, calls)).edit.masks).toEqual([])
  })
})
