import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { PhotoEdit, RedEye } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { findInFile, findInPreview } from '@/lib/retouch/eye-search'
import { MAX_EYES } from '@/lib/retouch/eyes'
import { withRetouch } from '@/lib/retouch/retouched'
import { m } from '@/paraglide/messages'
import { commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { saved } from '@/test/editor-masks'
import { api, edited, editorEnvironment, openEditor, pressed, save, type User } from '@/test/photo-editor'

import { useFullPhoto } from './use-full-photo'

vi.mock('@/lib/retouch/retouched')
vi.mock('@/lib/retouch/search')
vi.mock('@/lib/retouch/eye-search')
vi.mock('./use-full-photo')

editorEnvironment()

const eyeAt = (x: number, y: number): RedEye => ({ at: [x, y], radius: 0.01, least: 2 })
const withEyes = (...eyes: RedEye[]) => edited({ settings: { ...UNEDITED, eyes } })
type Found = Awaited<ReturnType<typeof findInPreview>>

/** Has the next search wait for what the test says. */
function heldSearch() {
  let answer: (found: Found) => void = () => {}
  vi.mocked(findInPreview).mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)))
  return (eye?: RedEye) => act(async () => answer({ eye, sure: true }))
}

beforeEach(() => {
  vi.mocked(withRetouch)
    .mockReset()
    .mockImplementation(async (source) => source as never)
  // There is a pupil wherever somebody taps.
  vi.mocked(findInPreview)
    .mockReset()
    .mockImplementation(async (_, { at }) => ({ eye: eyeAt(at[0], at[1]), sure: true }))
  vi.mocked(findInFile).mockReset()
  vi.mocked(useFullPhoto).mockReset().mockReturnValue({ state: 'idle' })
})

/** The photo is 976 pixels wide in a stage of 1000 × 800. */
const WIDE = 976
const pointer = (id: number, [x, y]: number[], pointerType = 'mouse') => ({
  pointerId: id,
  pointerType,
  button: 0,
  clientX: 12 + x * WIDE,
  clientY: 400 + (y - 1 / 3) * WIDE,
})

async function openTool(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_retouch() }))
  await user.click(await within(editor).findByRole('button', { name: m.edit_eyes() }))
  return editor
}
function layerOf(editor: HTMLElement) {
  const layer = [...editor.querySelectorAll<HTMLElement>('.touch-none.overflow-hidden')].at(-1)
  if (!layer) throw new Error('nothing to tap on')
  return layer
}
/** Taps, or drags from the first place to the last. */
async function tap(editor: HTMLElement, ...places: number[][]) {
  const layer = layerOf(editor)
  fireEvent.pointerDown(layer, pointer(1, places[0]))
  for (const place of places.slice(1)) fireEvent.pointerMove(layer, pointer(1, place))
  fireEvent.pointerUp(layer, pointer(1, places.at(-1) ?? []))
  fireEvent.lostPointerCapture(layer, pointer(1, places.at(-1) ?? []))
  await act(async () => {})
}
const marks = (editor: HTMLElement) => within(editor).queryAllByRole('button', { name: /^Red eye \d+$/ })
const chosen = (editor: HTMLElement) =>
  marks(editor)
    .find((mark) => mark.hasAttribute('aria-current'))
    ?.getAttribute('aria-label')
const named = (number: number) => m.edit_eye_name({ number })
const button = (editor: HTMLElement, name: string) => within(editor).getByRole('button', { name })
const says = (editor: HTMLElement, text: string) => within(editor).queryByText(text) !== null
const near = (x: number, y: number) => [expect.closeTo(x, 2), expect.closeTo(y, 2)]
const eyesOf = ({ eyes }: PhotoEdit) => eyes?.map(({ at }) => at)

describe('the correction of red eyes', () => {
  it('takes a tap for each, as a step that can be undone', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    expect(says(editor, m.edit_eye_about())).toBe(true)
    expect(within(editor).queryByRole('button', { name: m.edit_eye_delete() })).toBeNull()
    await tap(editor, [0.3, 0.2])
    expect(chosen(editor)).toBe(named(1))
    expect(vi.mocked(withRetouch).mock.lastCall?.[1].eyes).toHaveLength(1)
    await tap(editor, [0.5, 0.2])
    await tap(editor, [0.7, 0.2])
    await user.click(button(editor, m.edit_undo()))
    expect(marks(editor)).toHaveLength(2)
    const [, place, long, space] = vi.mocked(findInPreview).mock.calls[0]
    expect(place).toEqual({ at: near(0.3, 0.2), reach: expect.closeTo(10 / WIDE, 3) })
    expect([long, space]).toEqual([3000, 'srgb'])
    const { edit, steps } = await saved(user, editor, calls)
    expect(eyesOf(edit)).toEqual([near(0.3, 0.2), near(0.5, 0.2)])
    expect(steps?.map((step) => step.edit.eyes?.length).slice(0, 3)).toEqual([1, 2, 3])
  })

  it('says what to try when there is none, and changes nothing', async () => {
    api()
    vi.mocked(findInPreview).mockResolvedValue({ sure: true })
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await tap(editor, [0.3, 0.2])
    expect(says(editor, m.edit_eye_none())).toBe(true)
    expect(marks(editor)).toHaveLength(0)
    expect(button(editor, m.edit_undo()).getAttribute('aria-disabled')).toBe('true')
    vi.mocked(findInPreview).mockResolvedValue({ eye: eyeAt(0.4, 0.2), sure: true })
    await tap(editor, [0.4, 0.2])
    expect(says(editor, m.edit_eye_about())).toBe(true)
  })

  it('looks in the file for what is too small in the preview', async () => {
    const calls = api()
    vi.mocked(findInPreview).mockResolvedValue({ eye: eyeAt(0.31, 0.2), sure: false })
    vi.mocked(findInFile).mockResolvedValue(eyeAt(0.3, 0.2))
    const file = { image: new Image(), state: 'loaded' as const }
    let isThere = false
    vi.mocked(useFullPhoto).mockImplementation((_, needed) =>
      !needed ? { state: 'idle' } : isThere ? file : { state: 'loading' },
    )
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await tap(editor, [0.3, 0.2])
    expect(says(editor, m.edit_eye_loading())).toBe(true)
    expect(findInFile).not.toHaveBeenCalled()
    isThere = true
    // Whatever draws the editor again.
    await user.click(button(editor, m.edit_eyes()))
    await tap(editor, [0.6, 0.2])
    expect(vi.mocked(findInFile).mock.calls[0][0]).toBe(file.image)
    vi.mocked(findInFile).mockResolvedValue(undefined)
    expect(eyesOf((await saved(user, editor, calls)).edit)?.[0]).toEqual([0.3, 0.2])
  })

  it.each(['failed', 'unsupported'] as const)('makes do with the preview when the file is %s', async (state) => {
    const calls = api()
    vi.mocked(findInPreview).mockResolvedValue({ eye: eyeAt(0.31, 0.2), sure: false })
    vi.mocked(useFullPhoto).mockImplementation((_, needed) => ({ state: needed ? state : 'idle' }))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await tap(editor, [0.3, 0.2])
    expect(findInFile).not.toHaveBeenCalled()
    expect(eyesOf((await saved(user, editor, calls)).edit)).toEqual([[0.31, 0.2]])
  })

  it('never darkens a pupil twice', async () => {
    api(withEyes(eyeAt(0.3, 0.2), eyeAt(0.6, 0.2)))
    vi.mocked(findInPreview).mockResolvedValue({ eye: eyeAt(0.302, 0.2), sure: true })
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await tap(editor, [0.33, 0.2])
    expect(marks(editor)).toHaveLength(2)
    expect(chosen(editor)).toBe(named(1))
    expect(button(editor, m.edit_undo()).getAttribute('aria-disabled')).toBe('true')
  })

  it('takes a double click for one, and a search back before anything else', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const answer = heldSearch()
    await tap(editor, [0.3, 0.2])
    await tap(editor, [0.301, 0.2])
    await tap(editor, [0.6, 0.2])
    await user.click(button(editor, m.edit_undo()))
    await answer(eyeAt(0.3, 0.2))
    expect(findInPreview).toHaveBeenCalledOnce()
    expect(marks(editor)).toHaveLength(1)
  })

  it('is saved once it is found, and stays open to say that there is none', async () => {
    const calls = api(withEyes(eyeAt(0.8, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    let answer = heldSearch()
    await tap(editor, [0.3, 0.2])
    await save(user, editor)
    expect(commandsIn(calls)).toHaveLength(0)
    await answer()
    expect(says(editor, m.edit_eye_none())).toBe(true)
    expect(commandsIn(calls)).toHaveLength(0)
    answer = heldSearch()
    await tap(editor, [0.3, 0.2])
    await save(user, editor)
    await answer(eyeAt(0.3, 0.2))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
  })

  it('says when a photo takes no more, and when the search fails', async () => {
    api(withEyes(...Array.from({ length: MAX_EYES }, (_, index) => eyeAt(0.01 * index, 0.1))))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await tap(editor, [0.5, 0.5])
    expect(says(editor, m.edit_eye_full())).toBe(true)
    expect(findInPreview).not.toHaveBeenCalled()
    await tap(editor, [0.5, 0.1])
    await user.click(button(editor, m.edit_eye_delete()))
    vi.mocked(findInPreview).mockRejectedValue(new Error('gone'))
    await tap(editor, [0.5, 0.5])
    expect(await screen.findByText(m.error_unexpected())).toBeTruthy()
    expect(marks(editor)).toHaveLength(MAX_EYES - 1)
  })

  it('is not offered by a server that does not know of it, which is told nothing of it', async () => {
    const calls = api(null, {
      'GET /api/server': () => json(200, { version: '0.5.0', needsSetup: false, passkeys: false, editing: 10 }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.click(within(editor).getByRole('tab', { name: m.edit_retouch() }))
    expect(await within(editor).findByRole('button', { name: m.edit_spot_heal() })).toBeTruthy()
    expect(within(editor).queryByRole('button', { name: m.edit_eyes() })).toBeNull()
    await user.keyboard('r')
    expect('eyes' in (await saved(user, editor, calls)).edit).toBe(false)
  })
})

describe('a corrected eye', () => {
  it('is chosen by a tap on its ring, and removed by its button or by key', async () => {
    const calls = api(withEyes(eyeAt(0.3, 0.2), eyeAt(0.5, 0.2), eyeAt(0.7, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    expect(chosen(editor)).toBeUndefined()
    await tap(editor, [0.505, 0.2])
    expect(chosen(editor)).toBe(named(2))
    expect(findInPreview).not.toHaveBeenCalled()
    await user.click(button(editor, m.edit_eye_delete()))
    expect(marks(editor)).toHaveLength(2)
    act(() => marks(editor)[0].focus())
    expect(chosen(editor)).toBe(named(1))
    await user.keyboard('{Delete}')
    expect(eyesOf((await saved(user, editor, calls)).edit)).toEqual([[0.7, 0.2]])
  })

  it('is taken away for good with an empty list', async () => {
    const calls = api(withEyes(eyeAt(0.3, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await tap(editor, [0.3, 0.2])
    await user.keyboard('{Delete}')
    expect((await saved(user, editor, calls)).edit.eyes).toEqual([])
  })

  it('becomes the pupil it is dragged to, or stays where there is none', async () => {
    const calls = api(withEyes(eyeAt(0.3, 0.2), eyeAt(0.7, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    vi.mocked(findInPreview).mockResolvedValueOnce({ sure: true })
    await tap(editor, [0.302, 0.2], [0.4, 0.3], [0.402, 0.3])
    expect(says(editor, m.edit_eye_none())).toBe(true)
    // By as much as the pointer went.
    expect(vi.mocked(findInPreview).mock.calls[0][1].at).toEqual([expect.closeTo(0.4, 4), expect.closeTo(0.3, 4)])
    await tap(editor, [0.3, 0.2], [0.4, 0.3], [0.5, 0.4])
    expect(chosen(editor)).toBe(named(1))
    const { edit, steps } = await saved(user, editor, calls)
    expect(eyesOf(edit)).toEqual([near(0.5, 0.4), [0.7, 0.2]])
    expect(steps).toHaveLength(1)
  })

  it('stays when a second finger ends the drag', async () => {
    api(withEyes(eyeAt(0.3, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const layer = layerOf(editor)
    fireEvent.pointerDown(layer, pointer(1, [0.3, 0.2], 'touch'))
    fireEvent.pointerMove(layer, pointer(1, [0.4, 0.2], 'touch'))
    fireEvent.pointerDown(layer, pointer(2, [0.6, 0.2], 'touch'))
    fireEvent.lostPointerCapture(layer, pointer(1, [0.4, 0.2], 'touch'))
    fireEvent.pointerUp(layer, pointer(1, [0.4, 0.2], 'touch'))
    fireEvent.pointerUp(layer, pointer(2, [0.6, 0.2], 'touch'))
    await act(async () => {})
    expect(findInPreview).not.toHaveBeenCalled()
  })

  it('has its ring only while eyes are corrected, and that may be hidden', async () => {
    api(withEyes(eyeAt(0.3, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const rings = () => editor.querySelectorAll('circle.stroke-scrim-foreground')
    expect(rings()).toHaveLength(1)
    await user.click(button(editor, m.edit_spot_show()))
    expect(pressed(editor, m.edit_spot_show())).toBe('false')
    expect(rings()).toHaveLength(0)
    await user.click(button(editor, m.edit_compare_retouch()))
    expect(marks(editor)).toHaveLength(0)
    await user.click(button(editor, m.edit_compare_retouch()))
    await user.click(button(editor, m.edit_spot_copy()))
    expect(marks(editor)).toHaveLength(0)
    expect(pressed(editor, m.edit_spot_copy())).toBe('true')
    expect(says(editor, m.edit_spot_about())).toBe(true)
  })
})
