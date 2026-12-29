import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'
import { partOf } from '@/lib/color/painter'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { json } from '@/test/api'
import { renderApp } from '@/test/app'
import { named, openMasks, saved, settingsFor } from '@/test/editor-masks'
import { api, edited, editorEnvironment, findEditor, pressed } from '@/test/photo-editor'

vi.mock('@/lib/color/painter', async (load) => ({ ...(await load<object>()), partOf: vi.fn() }))

/** Fills what is tapped with one colour. */
const seen = (color: readonly number[]) =>
  vi.mocked(partOf).mockImplementation((_, { width, height }) => {
    const pixels = Array.from({ length: width * height }, () => [...color, 255]).flat()
    return new ImageData(new Uint8ClampedArray(pixels), width, height)
  })

editorEnvironment()
beforeEach(() => {
  vi.mocked(partOf).mockReset()
  seen([215, 189, 150])
})

const round: Mask = { circle: { centre: [0.5, 0.3], radii: [0.2, 0.1], feather: 50 } }
const brushed: Mask = { strokes: [{ radius: 0.05, softness: 50, points: [[0.5, 0.3]] }] }
const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })
const skin = { red: 1.6, yellow: 7.2, tolerance: 40 }

/** Goes down and up again on the photo, which lies in the middle of 1000 x 800 pixels. */
function tap(clientX: number, clientY: number) {
  // By its whole address: the viewer behind loads the unedited photo too.
  const stage = document.querySelector('img[src$="?unedited=true"]')?.closest('.bg-viewer')
  if (!stage) throw new Error('no photo')
  fireEvent.pointerDown(stage, { pointerId: 1, button: 0, clientX, clientY })
  fireEvent.pointerUp(stage, { pointerId: 1, button: 0, clientX, clientY })
}

describe('the colour a mask is left in', () => {
  it.each([
    ['a circle', round, m.edit_mask_circle()],
    ['strokes', brushed, m.edit_mask_brush()],
  ])('is tapped in the photo, for %s', async (_, mask, kind) => {
    const calls = api(withMasks(mask))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const chosen = settingsFor(editor, named(kind, 1))
    expect(within(chosen).queryByRole('group', { name: m.edit_mask_tint() })).toBeNull()
    await user.click(within(chosen).getByRole('button', { name: m.edit_mask_tint_pick() }))
    expect(within(editor).getByText(m.edit_mask_tint_about())).toBeTruthy()
    // Neither handles nor a brush are in the way.
    expect(within(editor).queryByRole('slider', { name: m.edit_mask_move() })).toBeNull()
    tap(500, 400)
    expect(pressed(editor, m.edit_mask_tint_pick())).toBe('false')
    expect(pressed(editor, m.edit_mask_area())).toBe('true')
    expect(within(chosen).getByRole('group', { name: m.edit_mask_tint() })).toBeTruthy()
    const tolerance = await within(chosen).findByRole('slider', { name: m.edit_mask_tolerance() })
    act(() => tolerance.focus())
    await user.keyboard('{ArrowRight}')

    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.masks).toEqual([{ ...mask, color: { ...skin, tolerance: 41 } }])
    expect(steps?.map((step) => step.edit.masks)).toEqual([[{ ...mask, color: skin }], edit.masks])
  })

  it('is taken away again', async () => {
    const calls = api(withMasks({ ...round, color: skin }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_tint_remove() }))
    expect(within(editor).queryByRole('group', { name: m.edit_mask_tint() })).toBeNull()
    expect((await saved(user, editor, calls)).edit.masks).toEqual([round])
  })

  it('cannot be told in the dark, which waits for another place until Escape', async () => {
    api(withMasks(round))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_tint_pick() }))
    seen([7, 6, 5])
    tap(500, 400)
    expect(await screen.findByText(m.edit_white_dark())).toBeTruthy()
    expect(pressed(editor, m.edit_mask_tint_pick())).toBe('true')
    await user.keyboard('{Escape}')
    expect(pressed(await findEditor(), m.edit_mask_tint_pick())).toBe('false')
    expect(within(editor).queryByRole('group', { name: m.edit_mask_tint() })).toBeNull()
  })

  it('is not offered where the server does not know it', async () => {
    api(withMasks(round), {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 7 }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await waitFor(() => expect(within(editor).getByRole('button', { name: m.edit_mask_invert() })).toBeTruthy())
    expect(within(editor).queryByRole('button', { name: m.edit_mask_tint_pick() })).toBeNull()
  })
})
