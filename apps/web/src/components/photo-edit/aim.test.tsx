import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { partOf } from '@/lib/color/painter'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { commandsIn } from '@/test/api'
import { renderApp } from '@/test/app'
import {
  api,
  edited,
  editorEnvironment,
  findEditor,
  openEditor,
  pressed,
  save,
  wideWindow,
  type User,
} from '@/test/photo-editor'

vi.mock('@/lib/color/painter', async (load) => ({ ...(await load<object>()), partOf: vi.fn() }))

const SHIRT = [190, 30, 40]
/** Between aqua and blue. */
const SEA = [40, 140, 170]
const WALL = [128, 128, 128]

/** Fills what is pressed with one colour. */
const seen = (color: readonly number[]) =>
  vi.mocked(partOf).mockImplementation((_, { width, height }) => {
    const pixels = Array.from({ length: width * height }, () => [...color, 255]).flat()
    return new ImageData(new Uint8ClampedArray(pixels), width, height)
  })

editorEnvironment()
beforeEach(() => {
  vi.mocked(partOf).mockReset()
  seen(SHIRT)
})

const layer = () => {
  const found = document.querySelector('.cursor-ns-resize > .touch-none')
  if (!found) throw new Error('no layer')
  return found
}
const press = (clientY = 400, more = {}) =>
  fireEvent.pointerDown(layer(), { pointerId: 1, button: 0, clientX: 500, clientY, ...more })
const move = (clientY: number, more = {}) =>
  fireEvent.pointerMove(layer(), { pointerId: 1, clientX: 500, clientY, ...more })
const letGo = () => fireEvent.pointerUp(layer(), { pointerId: 1 })
/** By so many steps upwards. */
const drag = (steps: number) => {
  press()
  move(400 - steps)
  move(400 - 2 * steps)
  letGo()
}
async function openRanges(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_colour() }))
  expect(within(editor).queryByRole('button', { name: m.edit_aim() })).toBeNull()
  await user.click(within(editor).getByRole('button', { name: m.edit_ranges() }))
  await user.click(within(editor).getByRole('button', { name: m.edit_aim() }))
  return editor
}
const range = (editor: HTMLElement, name: string) =>
  within(within(editor).getByRole('group', { name: m.edit_ranges() })).getByRole('button', { name })
/** Of the range that is chosen; the photo has a saturation of its own above. */
const amount = (editor: HTMLElement, name: string) =>
  within(editor).getAllByRole('textbox', { name }).at(-1)?.getAttribute('value')

describe('a colour changed on the photo', () => {
  it('changes by a drag up and down in one step, together with its neighbour', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    expect(within(editor).getByText(m.edit_aim_about())).toBeTruthy()
    drag(-30)
    expect(range(editor, m.edit_range_red()).getAttribute('aria-pressed')).toBe('true')
    expect(amount(editor, m.edit_saturation())).toBe('-30')

    seen(SEA)
    await user.click(within(editor).getByRole('button', { name: m.edit_luminance() }))
    drag(40)
    expect(range(editor, m.edit_range_aqua()).getAttribute('aria-pressed')).toBe('true')
    expect(within(editor).getByText(`${m.edit_range_aqua()}, ${m.edit_range_blue()}`)).toBeTruthy()
    expect(amount(editor, m.edit_luminance())).toBe('+40')
    // It stays on for the next one.
    expect(pressed(editor, m.edit_aim())).toBe('true')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const ranges = { red: { saturation: -30 }, aqua: { luminance: 40 }, blue: { luminance: 21 } }
    expect(commandsIn(calls)[0]).toMatchObject({ edit: { adjustments: { ranges } } })
    expect(commandsIn(calls)[0]).toHaveProperty('steps.length', 2)
  })

  it('goes on from what is set, no further than the sliders', async () => {
    const adjustments = { ranges: { red: { saturation: 70, hue: 10 } } }
    api(edited({ settings: { ...UNEDITED, adjustments } }))
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    drag(20)
    expect(amount(editor, m.edit_saturation())).toBe('+90')
    drag(20)
    expect(amount(editor, m.edit_saturation())).toBe('+100')
    expect(amount(editor, m.edit_hue())).toBe('+10')
  })

  it('only chooses the range by a tap', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    seen([70, 130, 40])
    drag(0)
    expect(range(editor, m.edit_range_green()).getAttribute('aria-pressed')).toBe('true')
    await save(user, editor)
    expect(commandsIn(calls)).toHaveLength(0)
  })

  it('says where there is no colour, and changes nothing there or beside the photo', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    fireEvent.pointerDown(layer(), { pointerId: 1, button: 0, clientX: 2, clientY: 2 })
    move(100)
    expect(partOf).not.toHaveBeenCalled()
    seen(WALL)
    drag(30)
    expect(within(editor).getByText(m.edit_aim_colourless())).toBeTruthy()
    expect(amount(editor, m.edit_saturation())).toBe('0')
  })

  it('takes back what a finger began when a second one lands at once', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    press(400, { pointerType: 'touch' })
    move(396, { pointerType: 'touch' })
    expect(amount(editor, m.edit_saturation())).toBe('0')
    move(360, { pointerType: 'touch' })
    expect(amount(editor, m.edit_saturation())).toBe('+20')
    fireEvent.lostPointerCapture(layer(), { pointerId: 1 })
    expect(amount(editor, m.edit_saturation())).toBe('0')
    move(300, { pointerType: 'touch' })
    expect(amount(editor, m.edit_saturation())).toBe('0')
  })

  it.each([
    ['undo', (user: User) => user.keyboard('{Control>}z{/Control}')],
    ['the button for it', (user: User) => user.click(screen.getByRole('button', { name: m.edit_undo() }))],
    [
      'a step of the history',
      async (user: User) => {
        const steps = within(screen.getByRole('region', { name: m.history_now() })).getAllByRole('listitem')
        await user.click(within(steps[1]).getAllByRole('button')[0])
      },
    ],
  ])('lets go in the middle of a drag when %s takes it back', async (_, takeBack) => {
    wideWindow(true)
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    await user.keyboard('h')
    drag(20)
    await user.click(within(editor).getByRole('button', { name: m.edit_luminance() }))
    const luminance = () => amount(editor, m.edit_luminance())
    press()
    move(300)
    expect(luminance()).toBe('+50')
    await takeBack(user)
    expect(luminance()).toBe('0')
    move(280)
    letGo()
    expect(luminance()).toBe('0')
    expect(amount(editor, m.edit_saturation())).toBe('+20')
    drag(10)
    expect(luminance()).toBe('+10')
  })

  it('gives way to the white balance and the other way round, and is left by Escape', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openRanges(user)
    await user.click(within(editor).getByRole('button', { name: m.edit_white_pick() }))
    expect(pressed(editor, m.edit_aim())).toBe('false')
    expect(pressed(editor, m.edit_white_pick())).toBe('true')
    await user.click(within(editor).getByRole('button', { name: m.edit_aim() }))
    expect(pressed(editor, m.edit_white_pick())).toBe('false')
    await user.keyboard('{Escape}')
    expect(pressed(await findEditor(), m.edit_aim())).toBe('false')
    expect(document.querySelector('.cursor-ns-resize')).toBeNull()
  })
})
