import { act, fireEvent, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mask, RetouchSpot } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { withRetouch } from '@/lib/retouch/retouched'
import { PatchSearch } from '@/lib/retouch/search'
import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
import { openMasks, saved } from '@/test/editor-masks'
import { api, edited, editorEnvironment, openCrop, openEditor, pixels, type User } from '@/test/photo-editor'

vi.mock('@/lib/retouch/retouched')
vi.mock('@/lib/retouch/search')

editorEnvironment()
beforeEach(() => {
  vi.mocked(withRetouch)
    .mockReset()
    .mockImplementation(async (source) => source as never)
  vi.mocked(PatchSearch.prototype.find)
    .mockReset()
    .mockImplementation(async ({ points }) => ({ pieces: [{ points: [...points], from: [0.1, 0] }], misfit: 0 }))
  vi.mocked(PatchSearch.prototype.misfit).mockReset().mockResolvedValue(0)
})

const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] } }
const dab = { radius: 0.05, softness: 50, points: [[0.5, 0.3]] }
const spot: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.2, 0.2]], from: [0.1, 0] }] }

/** The photo is 976 pixels wide in a stage of 1000 × 800. */
const WIDE = 976
const at = (x: number, y: number) => ({ clientX: 12 + x * WIDE, clientY: 400 + (y - 1 / 3) * WIDE })
const pointer = (place: { clientX: number; clientY: number }) => ({ pointerId: 1, button: 0, ...place })
const down = (on: Element, x: number, y: number) => fireEvent.pointerDown(on, pointer(at(x, y)))
const move = (on: Element, x: number, y: number) => fireEvent.pointerMove(on, pointer(at(x, y)))
/** Also tells what was asked for by it. */
async function up(on: Element, x: number, y: number) {
  fireEvent.pointerUp(on, pointer(at(x, y)))
  fireEvent.lostPointerCapture(on, pointer(at(x, y)))
  await act(async () => {})
}
const undo = (user: User) => user.keyboard('{Control>}z{/Control}')
const handle = (editor: HTMLElement, name: string) => within(editor).getByRole('slider', { name })
function layerOf(editor: HTMLElement, name: string) {
  const layer = editor.querySelector(name)
  if (!layer) throw new Error('no layer')
  return layer
}

describe('what is dragged when it becomes something else meanwhile', () => {
  it.each([
    ['is undone', '{Control>}z{/Control}', { width: 3000, height: 2000 }],
    ['is turned', 'r', { width: 2000, height: 2000 }],
  ])('is let go of when the crop %s', async (_, key, size) => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    const right = handle(editor, m.edit_side_right())
    const scale = (1000 - 56) / 3000
    const to = (clientX: number) => fireEvent.pointerMove(right, pointer({ clientX, clientY: 300 }))
    fireEvent.pointerDown(right, pointer({ clientX: 900, clientY: 300 }))
    to(900 - 1000 * scale)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 2000 }))
    await user.keyboard(key)
    to(900 - 1500 * scale)
    expect(pixels(editor)).toBe(m.info_pixels(size))
  })

  it('is let go of when a mask is undone', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, masks: [line] } }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const end = handle(editor, m.edit_mask_to())
    down(end, 0.5, 0.4)
    move(end, 0.6, 0.4)
    await undo(user)
    expect(editor.querySelectorAll('canvas.text-mask')).toHaveLength(0)
    move(end, 0.7, 0.5)
    await up(end, 0.7, 0.5)
    await user.keyboard('{Control>}{Shift>}z{/Shift}{/Control}')
    const { edit, steps } = await saved(user, editor, calls)
    expect(steps).toHaveLength(1)
    expect(edit.masks?.[0].gradient?.to).toEqual([expect.closeTo(0.6), expect.closeTo(0.4)])
  })

  it('is let go of when a point of the curve is undone', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    await user.click(await within(editor).findByRole('button', { name: m.edit_curve() }))
    const curve = layerOf(editor, 'svg.cursor-crosshair')
    vi.spyOn(curve, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 255, 255))
    Object.defineProperty(curve, 'clientWidth', { value: 255 })
    const points = () =>
      within(editor)
        .getAllByRole('slider')
        .filter((each) => each.hasAttribute('data-point'))
        .map((each) => each.getAttribute('aria-valuetext'))
    const ends = [m.edit_curve_position({ x: 0, y: 0 }), m.edit_curve_position({ x: 255, y: 255 })]
    fireEvent.pointerDown(curve, pointer({ clientX: 100, clientY: 55 }))
    expect(points()).toEqual([ends[0], m.edit_curve_position({ x: 100, y: 200 }), ends[1]])
    await undo(user)
    fireEvent.pointerMove(curve, pointer({ clientX: 120, clientY: 90 }))
    expect(points()).toEqual(ends)
  })

  it.each([
    ['its source', 0.3],
    ['the spot itself', 0.2],
  ])('is let go of when a spot is undone that is held by %s', async (_, x) => {
    api(edited({ settings: { ...UNEDITED, retouch: [spot] } }))
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.click(within(editor).getByRole('tab', { name: m.edit_retouch() }))
    const layer = layerOf(editor, '.touch-none .absolute.touch-none')
    const source = () => handle(editor, m.edit_spot_name({ number: 1 })).getAttribute('aria-valuetext')
    const opened = source()
    down(layer, 0.2, 0.2)
    await up(layer, 0.2, 0.2)
    down(layer, x, 0.2)
    move(layer, x, 0.4)
    await up(layer, x, 0.4)
    expect(source()).not.toBe(opened)
    down(layer, x, 0.4)
    move(layer, x, 0.45)
    await undo(user)
    expect(source()).toBe(opened)
    move(layer, x, 0.5)
    await up(layer, x, 0.5)
    expect(source()).toBe(opened)
  })

  it('is let go of when its spot is removed, and leaves the others alone', async () => {
    const other: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.6, 0.2]], from: [0.1, 0] }] }
    const calls = api(edited({ settings: { ...UNEDITED, retouch: [spot, other] } }))
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.click(within(editor).getByRole('tab', { name: m.edit_retouch() }))
    const layer = layerOf(editor, '.touch-none .absolute.touch-none')
    act(() => handle(editor, m.edit_spot_name({ number: 1 })).focus())
    down(layer, 0.3, 0.2)
    move(layer, 0.3, 0.3)
    await user.keyboard('{Delete}')
    move(layer, 0.3, 0.4)
    await up(layer, 0.3, 0.4)
    expect((await saved(user, editor, calls)).edit.retouch).toEqual([other])
  })

  it('is let go of when a stroke is undone while the next one is drawn', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, masks: [{ strokes: [dab] }] } }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const paper = layerOf(editor, '.cursor-none')
    down(paper, 0.2, 0.2)
    await up(paper, 0.2, 0.2)
    down(paper, 0.6, 0.2)
    await undo(user)
    move(paper, 0.7, 0.2)
    await up(paper, 0.7, 0.2)
    down(paper, 0.8, 0.2)
    await up(paper, 0.8, 0.2)
    const strokes = (await saved(user, editor, calls)).edit.masks?.[0].strokes
    expect(strokes?.map(({ points }) => points[0][0])).toEqual([0.5, expect.closeTo(0.8, 2)])
  })
})
