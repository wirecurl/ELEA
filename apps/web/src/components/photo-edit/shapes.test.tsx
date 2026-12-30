import { act, fireEvent, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { Mask, MaskPart } from '@/lib/api/schema.gen'
import { MAX_PARTS, MAX_SHAPES } from '@/lib/masks'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { json } from '@/test/api'
import { renderApp } from '@/test/app'
import { named, openMasks, saved, settingsFor } from '@/test/editor-masks'
import { api, edited, editorEnvironment, pressed, type User } from '@/test/photo-editor'

editorEnvironment()

const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] } }
const circle = { centre: [0.5, 0.3], radii: [0.2, 0.1], feather: 50 }
const dab = { radius: 0.05, softness: 50, points: [[0.5, 0.3]] }
const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })

const [GRADIENT, CIRCLE, BRUSH] = [m.edit_mask_gradient(), m.edit_mask_circle(), m.edit_mask_brush()]
const [ADD, SUBTRACT, WITHIN] = [m.edit_shape_add(), m.edit_shape_subtract(), m.edit_shape_within()]
const shape = (joining: string, kind: string) => m.edit_shape_name({ joining, kind })

const list = (editor: HTMLElement) => within(editor).queryByRole('list', { name: m.edit_shapes() })
function shapes(editor: HTMLElement) {
  const found = list(editor)
  return found ? within(found).getAllByRole('button') : []
}
const texts = (editor: HTMLElement) => shapes(editor).map(({ textContent }) => textContent)
const chosen = (editor: HTMLElement) => shapes(editor).find((entry) => entry.hasAttribute('aria-current'))?.textContent
const pick = (user: User, editor: HTMLElement, name: string) => user.click(within(editor).getByRole('button', { name }))
const handle = (editor: HTMLElement, name: string) => within(editor).getByRole('slider', { name })
const others = (editor: HTMLElement) => editor.querySelectorAll('[data-slot=other-shapes] polygon').length / 2

/** The entries of the menu for a further shape once it is said what that is to do. */
async function openJoining(user: User, editor: HTMLElement, joining: string) {
  await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
  await user.click(await screen.findByRole('menuitem', { name: joining }))
  return screen.getAllByRole('menuitem').slice(1)
}
async function join(user: User, editor: HTMLElement, joining: string, kind: string) {
  await openJoining(user, editor, joining)
  await user.click(screen.getByRole('menuitem', { name: kind }))
}
async function more(user: User, editor: HTMLElement, mask: string, entry: string, role = 'menuitem') {
  await user.click(within(settingsFor(editor, mask)).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole(role, { name: new RegExp(`^${entry}`) }))
}
function paint(editor: HTMLElement, x: number, y: number) {
  const layer = editor.querySelector('.cursor-none')
  if (!layer) throw new Error('nothing to paint on')
  const event = { pointerId: 1, button: 0, clientX: 12 + x * 976, clientY: 400 + (y - 1 / 3) * 976 }
  fireEvent.pointerDown(layer, event)
  fireEvent.pointerUp(layer, event)
  fireEvent.lostPointerCapture(layer, event)
}

describe('the shapes of a mask in the editor', () => {
  it('are not spoken of while there is only one', async () => {
    api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    expect(list(editor)).toBeNull()
    expect(others(editor)).toBe(0)
    await user.click(within(settingsFor(editor, named(GRADIENT, 1))).getByRole('button', { name: m.menu_more() }))
    expect(await screen.findByRole('menuitem', { name: m.edit_mask_duplicate() })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: m.edit_shape_invert() })).toBeNull()
  })

  it('are added, moved and saved one by one', async () => {
    const calls = api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await join(user, editor, SUBTRACT, CIRCLE)
    expect(texts(editor)).toEqual([GRADIENT, shape(SUBTRACT, CIRCLE)])
    expect(chosen(editor)).toBe(shape(SUBTRACT, CIRCLE))
    expect(pressed(editor, m.edit_mask_area())).toBe('true')
    // Both ends of the gradient show, and only the circle has handles.
    expect(others(editor)).toBe(2)
    expect(within(editor).queryByRole('slider', { name: m.edit_mask_to() })).toBeNull()
    expect(within(editor).getByRole('group', { name: shape(SUBTRACT, CIRCLE) })).toBeTruthy()
    act(() => handle(editor, m.edit_mask_move()).focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    act(() => handle(editor, m.edit_mask_feather()).focus())
    await user.keyboard('{ArrowRight}')

    await pick(user, editor, GRADIENT)
    expect(others(editor)).toBe(1)
    act(() => handle(editor, m.edit_mask_to()).focus())
    await user.keyboard('{Shift>}{ArrowDown}{/Shift}')
    await join(user, editor, WITHIN, GRADIENT)

    const { edit, steps } = await saved(user, editor, calls)
    const [{ gradient, parts }] = edit.masks ?? []
    expect(gradient?.from).toEqual([0.5, 0.1])
    expect(gradient?.to[1]).toBeCloseTo(0.5)
    expect(parts?.[0]).toMatchObject({ subtracts: true, circle: { feather: 51 } })
    expect(parts?.[0].inverted).toBeUndefined()
    expect(parts?.[0].circle?.centre[0]).toBeCloseTo(0.6)
    expect(parts?.[1]).toMatchObject({ subtracts: true, inverted: true, gradient: expect.anything() })
    expect(steps).toHaveLength(5)
  })

  it('are added by keys alone, and one can go back in the menu', async () => {
    api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    act(() => within(editor).getByRole('button', { name: m.edit_mask_add() }).focus())
    await user.keyboard('{Enter}')
    const entry = await screen.findByRole('menuitem', { name: SUBTRACT })
    act(() => entry.focus())
    await user.keyboard('{Enter}')
    expect(document.activeElement?.textContent).toBe(GRADIENT)
    await user.keyboard('{ArrowUp}{Enter}')
    expect(document.activeElement?.textContent).toBe(SUBTRACT)
    await user.keyboard('{ArrowDown}{Enter}{ArrowDown}{Enter}')
    expect(chosen(editor)).toBe(shape(WITHIN, CIRCLE))
  })

  it('of a brush begin with its first stroke, and go with its undoing', async () => {
    const calls = api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await join(user, editor, WITHIN, BRUSH)
    expect(texts(editor)).toEqual([GRADIENT, shape(WITHIN, BRUSH)])
    expect(within(editor).queryByRole('button', { name: m.edit_brush_erase() })).toBeNull()
    paint(editor, 0.2, 0.2)
    await user.keyboard('{Control>}z{/Control}')
    expect(chosen(editor)).toBe(shape(WITHIN, BRUSH))
    paint(editor, 0.3, 0.3)
    // What is painted is what the mask is left in, so the brush adds to that.
    await user.click(within(editor).getByRole('button', { name: m.edit_brush_erase() }))
    paint(editor, 0.4, 0.3)
    const [{ strokes, parts }] = (await saved(user, editor, calls)).edit.masks ?? []
    expect(strokes).toBeUndefined()
    expect(parts).toHaveLength(1)
    expect(parts?.[0]).toMatchObject({ subtracts: true, inverted: true })
    expect(parts?.[0].strokes?.map(({ erases }) => erases ?? false)).toEqual([false, true])
  })

  it('that were not painted are none', async () => {
    api(withMasks(line))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await join(user, editor, ADD, BRUSH)
    await pick(user, editor, GRADIENT)
    expect(list(editor)).toBeNull()
  })

  it.each<[string, MaskPart, boolean[]]>([
    ['added', {}, [false, true]],
    ['added all around it', { inverted: true }, [true, false]],
    ['taken away', { subtracts: true }, [false, true]],
    ['what the mask is left in', { subtracts: true, inverted: true }, [false, true]],
  ])('are painted and erased as they are meant when they are %s', async (_, how, erased) => {
    const calls = api(withMasks({ ...line, parts: [{ circle, ...how }] }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await user.click(shapes(editor)[1])
    await user.keyboard('b')
    paint(editor, 0.3, 0.3)
    await user.keyboard('x')
    paint(editor, 0.4, 0.3)
    const [{ strokes, parts }] = (await saved(user, editor, calls)).edit.masks ?? []
    expect(strokes).toBeUndefined()
    expect(parts?.[0].strokes?.map(({ erases }) => erases ?? false)).toEqual(erased)
  })

  it('do something else, are inverted and deleted from the menu of the mask', async () => {
    const calls = api(withMasks({ ...line, parts: [{ circle }, { strokes: [dab], subtracts: true }] }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const mask = named(GRADIENT, 1)
    await more(user, editor, mask, m.edit_shape_invert())
    expect(texts(editor)[0]).toBe(`${GRADIENT}${m.edit_shape_inverted()}`)
    await user.click(shapes(editor)[1])
    await more(user, editor, mask, m.edit_shape_invert())
    expect(texts(editor)[1]).toBe(`${shape(ADD, CIRCLE)}${m.edit_shape_inverted()}`)
    await more(user, editor, mask, SUBTRACT, 'menuitemradio')
    expect(texts(editor)[1]).toBe(shape(SUBTRACT, CIRCLE))
    // Taking away all around it is leaving only what is within.
    await more(user, editor, mask, m.edit_shape_invert())
    expect(texts(editor)[1]).toBe(shape(WITHIN, CIRCLE))
    await user.click(shapes(editor)[2])
    await more(user, editor, mask, m.edit_shape_delete())
    expect(chosen(editor)).toBe(shape(WITHIN, CIRCLE))
    expect((await saved(user, editor, calls)).edit.masks).toEqual([
      { ...line, inverted: true, parts: [{ circle, subtracts: true, inverted: true }] },
    ])
  })

  it('are deleted by key, the first with its mask', async () => {
    const calls = api(withMasks({ ...line, parts: [{ circle }, { circle, subtracts: true }] }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await user.click(shapes(editor)[1])
    await user.keyboard('{Delete}')
    expect(texts(editor)).toEqual([GRADIENT, shape(SUBTRACT, CIRCLE)])
    expect(chosen(editor)).toBe(GRADIENT)
    await user.keyboard('{Delete}')
    expect(within(editor).getByText(m.edit_masks_empty())).toBeTruthy()
    await user.keyboard('{Control>}z{/Control}')
    expect((await saved(user, editor, calls)).edit.masks).toEqual([{ ...line, parts: [{ circle, subtracts: true }] }])
  })

  it('are turned round with all of the mask', async () => {
    const parts = [{ circle }, { strokes: [dab], subtracts: true, inverted: true }]
    const calls = api(withMasks({ ...line, parts }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_invert() }))
    expect(texts(editor)).toEqual([
      `${GRADIENT}${m.edit_shape_inverted()}`,
      shape(SUBTRACT, CIRCLE),
      `${shape(ADD, BRUSH)}${m.edit_shape_inverted()}`,
    ])
    expect((await saved(user, editor, calls)).edit.masks).toEqual([
      {
        ...line,
        inverted: true,
        parts: [
          { circle, subtracts: true },
          { strokes: [dab], inverted: true },
        ],
      },
    ])
  })

  it('are told apart by a number where two would be called the same', async () => {
    api(withMasks({ ...line, parts: [{ circle }, { circle }, { circle, subtracts: true }] }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    expect(texts(editor)).toEqual([
      GRADIENT,
      named(shape(ADD, CIRCLE), 1),
      named(shape(ADD, CIRCLE), 2),
      shape(SUBTRACT, CIRCLE),
    ])
  })

  const full = { ...line, parts: Array.from({ length: MAX_PARTS }, () => ({ circle })) }
  it('are no more than a mask may have', async () => {
    api(withMasks(full))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    for (const entry of await openJoining(user, editor, ADD)) {
      expect(entry.getAttribute('aria-disabled')).toBe('true')
      expect(within(entry).getByText(m.edit_shapes_most({ count: MAX_PARTS + 1 }))).toBeTruthy()
    }
  })

  it('are no more than those of a photo may be together', async () => {
    api(withMasks({ ...line, parts: full.parts.slice(1) }, full, full))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const words = m.edit_shapes_most_all({ count: MAX_SHAPES })
    await user.click(within(settingsFor(editor, named(GRADIENT, 1))).getByRole('button', { name: m.menu_more() }))
    // One more would fit, all of this mask again would not.
    expect(within(await screen.findByRole('menuitem', { name: /^Duplicate/ })).getByText(words)).toBeTruthy()
    await user.keyboard('{Escape}')
    await join(user, editor, SUBTRACT, CIRCLE)
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
    const entry = (await screen.findAllByRole('menuitem'))[0]
    expect(entry.getAttribute('aria-disabled')).toBe('true')
    expect(within(entry).getByText(words)).toBeTruthy()
  })

  it('are not offered where the server does not know them, nor all but a range', async () => {
    api(withMasks({ ...line, brightness: { low: 20, high: 80 } }), {
      'GET /api/server': () => json(200, { version: '0.5.0', needsSetup: false, passkeys: false, editing: 9 }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await within(editor).findByRole('button', { name: m.edit_mask_tint_pick() })
    expect(within(editor).queryByRole('button', { name: m.edit_mask_range_but() })).toBeNull()
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
    expect(await screen.findAllByRole('menuitem')).toHaveLength(3)
  })
})

describe('all but a range', () => {
  it('is what a mask is left in when asked for, and stays when the range changes', async () => {
    const color = { red: 1, yellow: 7, tolerance: 40 }
    const calls = api(withMasks({ ...line, color }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    // All brightness is no range, which has no other side.
    expect(within(editor).queryByRole('button', { name: m.edit_mask_range_but() })).toBeNull()
    const [low] = within(editor).getAllByRole('slider', { name: m.edit_mask_brightness() })
    act(() => low.focus())
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
    expect(document.activeElement).toBe(low)
    await pick(user, editor, m.edit_mask_range_but())
    expect(within(editor).getByText(m.edit_mask_but_bright())).toBeTruthy()
    act(() => low.focus())
    await user.keyboard('{ArrowRight}')
    await pick(user, editor, m.edit_mask_tint_but())
    act(() => handle(editor, m.edit_mask_tolerance()).focus())
    await user.keyboard('{ArrowRight}')
    await pick(user, editor, m.edit_mask_tint_but())
    expect(pressed(editor, m.edit_mask_tint_but())).toBe('true')
    expect((await saved(user, editor, calls)).edit.masks).toEqual([
      {
        ...line,
        brightness: { low: 11, high: 100, inverted: true },
        color: { ...color, tolerance: 41, inverted: true },
      },
    ])
  })
})
