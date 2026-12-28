import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { UNEDITED } from '@/lib/photo-edit'
import { partOf } from '@/lib/color/painter'
import { m } from '@/paraglide/messages'
import { commandsIn } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, findEditor, openEditor, pressed, save, type User } from '@/test/photo-editor'

vi.mock('@/lib/color/painter', async (load) => ({ ...(await load<object>()), partOf: vi.fn() }))

const LAMP = [180, 150, 110]

/** Fills what is tapped with one colour. */
const seen = (color: readonly number[]) =>
  vi.mocked(partOf).mockImplementation((_, { width, height }) => {
    const pixels = Array.from({ length: width * height }, () => [...color, 255]).flat()
    return new ImageData(new Uint8ClampedArray(pixels), width, height)
  })

editorEnvironment()
beforeEach(() => {
  vi.mocked(partOf).mockReset()
  seen(LAMP)
})

/** By its whole address: the viewer behind loads the unedited photo too. */
const stage = () => {
  const found = document.querySelector('img[src$="?unedited=true"]')?.closest('.bg-viewer')
  if (!found) throw new Error('no photo')
  return found
}
/** Goes down and up again on the photo, which lies in the middle of 1000 x 800 pixels. */
const tap = (clientX: number, clientY: number, to = clientX) => {
  fireEvent.pointerDown(stage(), { pointerId: 1, button: 0, clientX, clientY })
  fireEvent.pointerUp(stage(), { pointerId: 1, button: 0, clientX: to, clientY })
}
async function openColour(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_colour() }))
  return editor
}
const amount = (editor: HTMLElement, name: string) =>
  within(editor).getByRole('textbox', { name }).getAttribute('value')

describe('white balance by a tap', () => {
  it('makes what was tapped grey in one step, and lets go of the photo', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openColour(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_white_pick() }))
    expect(within(editor).getByText(m.edit_white_about())).toBeTruthy()
    tap(500, 400)
    expect(amount(editor, m.edit_temperature())).toBe('-82')
    expect(amount(editor, m.edit_tint())).toBe('-10')
    expect(pressed(editor, m.edit_white_pick())).toBe('false')
    expect(within(editor).queryByText(m.edit_white_about())).toBeNull()
    // The photo only moves again.
    seen([120, 135, 158])
    tap(300, 400)
    expect(amount(editor, m.edit_temperature())).toBe('-82')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const adjustments = { temperature: -82, tint: -10 }
    expect(commandsIn(calls)[0]).toMatchObject({ edit: { adjustments }, steps: [{ edit: { adjustments } }] })
  })

  it('measures the file, whatever the edit makes of it', async () => {
    const adjustments = { exposure: 1, temperature: 60, tint: 20, saturation: -100 }
    api(edited({ settings: { ...UNEDITED, adjustments } }))
    const { user } = renderApp('/photos/a')
    const editor = await openColour(user)
    await user.keyboard('w')
    tap(500, 400)
    expect(amount(editor, m.edit_temperature())).toBe('-82')
    expect(amount(editor, m.edit_tint())).toBe('-10')
    expect(amount(editor, m.edit_saturation())).toBe('-100')
  })

  it('finds the place in a photo that is mirrored, turned and cropped', async () => {
    const crop = { left: 0.5, top: 0, width: 0.5, height: 1 }
    api(edited({ settings: { ...UNEDITED, mirrored: true, quarterTurns: 2, crop } }))
    const { user } = renderApp('/photos/a')
    await openColour(user)
    await user.keyboard('w')
    // Mirrored and turned by half, the file only stands on its head. The middle of the right half is at three quarters.
    tap(500, 400)
    const [, patch] = vi.mocked(partOf).mock.lastCall ?? []
    expect(patch && patch.left + patch.width / 2).toBeCloseTo(0.75 * 2048, -1)
    expect(patch && patch.top + patch.height / 2).toBeCloseTo(0.5 * 1365, -1)
  })

  it.each([
    ['too bright', [255, 255, 250], m.edit_white_bright],
    ['too dark', [10, 9, 12], m.edit_white_dark],
    ['too colourful', [190, 30, 40], m.edit_white_colourful],
  ])('says when a place is %s, and waits for another', async (_, color, reason) => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openColour(user)
    await user.keyboard('w')
    seen(color)
    tap(500, 400)
    expect(await screen.findByText(reason())).toBeTruthy()
    expect(amount(editor, m.edit_temperature())).toBe('0')
    seen(LAMP)
    tap(480, 400)
    expect(amount(editor, m.edit_temperature())).toBe('-82')
  })

  it('picks nothing by a drag or beside the photo', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openColour(user)
    await user.keyboard('w')
    tap(500, 400, 540)
    tap(2, 2)
    expect(partOf).not.toHaveBeenCalled()
    expect(pressed(editor, m.edit_white_pick())).toBe('true')
  })

  it('is left by Escape, which closes the editor only then, and by going to another part', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    // The key leads to its part.
    await user.keyboard('w')
    expect(pressed(editor, m.edit_white_pick())).toBe('true')
    await user.keyboard('{Escape}')
    expect(pressed(await findEditor(), m.edit_white_pick())).toBe('false')
    await user.keyboard('w')
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    await user.click(within(editor).getByRole('tab', { name: m.edit_colour() }))
    expect(pressed(editor, m.edit_white_pick())).toBe('false')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
  })
})
