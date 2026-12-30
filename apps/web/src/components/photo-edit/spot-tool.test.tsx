import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import type { Found, Stroke } from '@/lib/retouch/module'
import { withRetouch } from '@/lib/retouch/retouched'
import { PatchSearch } from '@/lib/retouch/search'
import { radiusOfSize } from '@/lib/retouch/shape'
import { MAX_SPOTS } from '@/lib/retouch/spots'
import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
import { saved } from '@/test/editor-masks'
import { api, edited, editorEnvironment, openEditor, pressed, type User } from '@/test/photo-editor'

vi.mock('@/lib/retouch/retouched')
vi.mock('@/lib/retouch/search')

editorEnvironment()

const FROM = [0.1, 0]
const spotAt = (x: number, y: number): RetouchSpot => ({ radius: 0.01, pieces: [{ points: [[x, y]], from: FROM }] })
const withSpotsOf = (...retouch: RetouchSpot[]) => edited({ settings: { ...UNEDITED, retouch } })

/** What there is for every stroke. */
const patches = ({ points }: Stroke): Found => ({
  pieces: [{ points: points.map((point) => [...point]), from: FROM }],
  misfit: 0,
})
/** Has the next search wait for what the test says. */
function heldSearch() {
  let answer: (found: Found | undefined) => void = () => {}
  vi.mocked(PatchSearch.prototype.find).mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)))
  return (found: Found | undefined) => act(async () => answer(found))
}

beforeEach(() => {
  vi.mocked(withRetouch)
    .mockReset()
    .mockImplementation(async (source) => source as never)
  vi.mocked(PatchSearch.prototype.find)
    .mockReset()
    .mockImplementation(async (stroke) => patches(stroke))
  vi.mocked(PatchSearch.prototype.misfit).mockReset().mockResolvedValue(0)
})

/** The photo is 976 pixels wide in a stage of 1000 × 800. */
const WIDE = 976
const at = (x: number, y: number) => ({ clientX: 12 + x * WIDE, clientY: 400 + (y - 1 / 3) * WIDE })
const finger = (pointerId: number, [x, y]: number[]) => ({ pointerId, pointerType: 'touch', button: 0, ...at(x, y) })

async function openTool(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_retouch() }))
  await within(editor).findByRole('group', { name: m.edit_spot_switch() })
  return editor
}
function layerOf(editor: HTMLElement) {
  const layer = editor.querySelector('.touch-none .absolute.touch-none')
  if (!layer) throw new Error('nothing to tap on')
  return layer
}
async function draw(editor: HTMLElement, ...[first, ...rest]: number[][]) {
  const layer = layerOf(editor)
  const last = finger(1, rest.at(-1) ?? first)
  fireEvent.pointerDown(layer, finger(1, first))
  for (const place of rest) fireEvent.pointerMove(layer, finger(1, place))
  fireEvent.pointerUp(layer, last)
  fireEvent.lostPointerCapture(layer, last)
  // What was asked for is answered.
  await act(async () => {})
}
const dots = (editor: HTMLElement) =>
  within(editor)
    .queryAllByRole('slider')
    .filter((dot) => dot.hasAttribute('aria-roledescription'))
const chosen = (editor: HTMLElement) =>
  dots(editor)
    .find((dot) => dot.hasAttribute('aria-current'))
    ?.getAttribute('aria-label')
const named = (number: number) => m.edit_spot_name({ number })
const sizeOf = (editor: HTMLElement) =>
  within(editor).getByRole<HTMLInputElement>('slider', { name: m.edit_brush_size() })
const says = (editor: HTMLElement, text: string) => within(editor).queryByText(text) !== null
const button = (editor: HTMLElement, name: string) => within(editor).getByRole('button', { name })
const near = (x: number, y: number) => [expect.closeTo(x, 2), expect.closeTo(y, 2)]

describe('the retouching of a photo', () => {
  it('sets a spot by a tap and a stroke by a drag, each as a step', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    expect(says(editor, m.edit_spot_about())).toBe(true)
    expect(within(editor).queryByRole('button', { name: m.edit_spot_show() })).toBeNull()

    await draw(editor, [0.2, 0.2])
    expect(chosen(editor)).toBe(named(1))
    await draw(editor, [0.5, 0.2], [0.6, 0.2], [0.7, 0.2])
    expect(chosen(editor)).toBe(named(2))
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.retouch).toEqual([
      { radius: radiusOfSize(45), pieces: [{ points: [near(0.2, 0.2)], from: FROM }] },
      { radius: radiusOfSize(45), pieces: [{ points: [near(0.5, 0.2), near(0.7, 0.2)], from: FROM }] },
    ])
    expect(steps?.map((step) => step.edit.retouch?.length)).toEqual([1, 2])
    expect(vi.mocked(PatchSearch.prototype.find).mock.calls[1][0].others).toEqual([edit.retouch?.[0]])
  })

  it('takes the next stroke while patches for one are looked for', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const answer = heldSearch()
    await draw(editor, [0.2, 0.2])
    // The second click of a double one.
    await draw(editor, [0.201, 0.2])
    await draw(editor, [0.6, 0.2])
    expect(PatchSearch.prototype.find).toHaveBeenCalledOnce()
    expect(dots(editor)).toHaveLength(0)
    await answer({ pieces: spotAt(0.2, 0.2).pieces, misfit: 0 })
    expect(dots(editor)).toHaveLength(2)
    expect((await saved(user, editor, calls)).edit.retouch).toHaveLength(2)
  })

  it('takes a search back before anything else, and saves only once they are done', async () => {
    const calls = api(withSpotsOf(spotAt(0.8, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const answer = heldSearch()
    await draw(editor, [0.2, 0.2])
    await draw(editor, [0.6, 0.2])
    await user.click(button(editor, m.edit_undo()))
    await user.click(button(editor, m.ui_save()))
    expect(calls.filter(({ method, path }) => method === 'POST' && path === '/api/commands')).toHaveLength(0)
    await answer({ pieces: spotAt(0.2, 0.2).pieces, misfit: 0 })
    await waitFor(() =>
      expect(calls.filter(({ method, path }) => method === 'POST' && path === '/api/commands')).toHaveLength(1),
    )
    expect(PatchSearch.prototype.find).toHaveBeenCalledOnce()
  })

  it('has the last one chosen, unless another was by hand meanwhile', async () => {
    api(withSpotsOf(spotAt(0.8, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const found = { pieces: spotAt(0.2, 0.2).pieces, misfit: 0 }
    let answer = heldSearch()
    await draw(editor, [0.2, 0.2])
    await draw(editor, [0.6, 0.2])
    await answer(found)
    expect(chosen(editor)).toBe(named(3))
    answer = heldSearch()
    await draw(editor, [0.4, 0.4])
    await draw(editor, [0.8, 0.2])
    await answer(found)
    expect(dots(editor)).toHaveLength(4)
    expect(chosen(editor)).toBe(named(1))
  })

  it('leaves the one chosen that is being dragged', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const [answerFirst, answer] = [heldSearch(), heldSearch()]
    await draw(editor, [0.2, 0.2])
    await draw(editor, [0.6, 0.2])
    await answerFirst({ pieces: spotAt(0.2, 0.2).pieces, misfit: 0 })
    const layer = layerOf(editor)
    fireEvent.pointerDown(layer, finger(1, [0.3, 0.2]))
    await answer({ pieces: spotAt(0.6, 0.2).pieces, misfit: 0 })
    fireEvent.pointerMove(layer, finger(1, [0.3, 0.3]))
    fireEvent.pointerUp(layer, finger(1, [0.3, 0.3]))
    fireEvent.lostPointerCapture(layer, finger(1, [0.3, 0.3]))
    await act(async () => {})
    expect(chosen(editor)).toBe(named(1))
    const { retouch } = (await saved(user, editor, calls)).edit
    expect(retouch?.map(({ pieces }) => pieces[0].from)).toEqual([near(0.1, 0.1), FROM])
  })

  it('stays open to say that there is nothing to show', async () => {
    const calls = api(withSpotsOf(spotAt(0.8, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const answer = heldSearch()
    await draw(editor, [0.2, 0.2])
    await user.click(button(editor, m.ui_save()))
    await answer(undefined)
    expect(says(editor, m.edit_spot_none())).toBe(true)
    expect(calls.filter(({ path }) => path === '/api/commands')).toHaveLength(0)
    expect(button(editor, m.ui_save()).hasAttribute('disabled')).toBe(false)
  })

  it('says when there is nothing to show, and leaves no spot then', async () => {
    api()
    vi.mocked(PatchSearch.prototype.find).mockResolvedValue(undefined)
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    expect(says(editor, m.edit_spot_none())).toBe(true)
    expect(dots(editor)).toHaveLength(0)
    expect(button(editor, m.edit_undo()).getAttribute('aria-disabled')).toBe('true')
  })

  it('says when no further spot fits', async () => {
    const many = Array.from({ length: MAX_SPOTS }, (_, index) => spotAt(0.05 + index * 0.008, 0.1))
    api(withSpotsOf(...many))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.5, 0.5])
    expect(says(editor, m.edit_spot_full())).toBe(true)
    expect(PatchSearch.prototype.find).not.toHaveBeenCalled()
  })

  it('says quietly what may not fit, until something else is done', async () => {
    api()
    vi.mocked(PatchSearch.prototype.find).mockImplementation(async (stroke) => ({ ...patches(stroke), misfit: 0.1 }))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    expect(says(editor, m.edit_spot_poor())).toBe(true)
    await user.click(button(editor, m.edit_spot_copy()))
    expect(says(editor, m.edit_spot_poor())).toBe(false)
    expect(says(editor, m.edit_spot_about())).toBe(true)
  })

  it('says nothing more of a spot once that is undone, also when it was yet to be looked at', async () => {
    api(withSpotsOf(spotAt(0.2, 0.2)))
    const misfit = vi.mocked(PatchSearch.prototype.misfit).mockResolvedValue(undefined)
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    await draw(editor, [0.3, 0.2], [0.35, 0.3], [0.4, 0.4])
    expect(says(editor, m.edit_spot_poor())).toBe(true)
    await user.keyboard('{Control>}z{/Control}')
    expect(says(editor, m.edit_spot_poor())).toBe(false)

    let answer = () => {}
    misfit.mockReturnValue(new Promise((resolve) => (answer = () => resolve(undefined))))
    await draw(editor, [0.3, 0.2], [0.35, 0.3], [0.4, 0.4])
    await user.keyboard('{Control>}z{/Control}')
    await act(async () => answer())
    expect(says(editor, m.edit_spot_poor())).toBe(false)
  })

  it('says that patches could not be looked for', async () => {
    api()
    vi.mocked(PatchSearch.prototype.find).mockRejectedValue(new Error('gone'))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    expect(await screen.findByText(m.error_unexpected())).toBeTruthy()
    expect(dots(editor)).toHaveLength(0)
  })

  it('is no spot when a second finger lands with the first', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const layer = layerOf(editor)
    const clock = vi.spyOn(performance, 'now').mockReturnValue(performance.now())
    fireEvent.pointerDown(layer, finger(1, [0.4, 0.3]))
    fireEvent.pointerMove(layer, finger(1, [0.45, 0.3]))
    fireEvent.pointerDown(layer, finger(2, [0.6, 0.3]))
    fireEvent.lostPointerCapture(layer, finger(1, [0.45, 0.3]))
    clock.mockRestore()
    fireEvent.pointerUp(layer, finger(1, [0.45, 0.3]))
    fireEvent.pointerUp(layer, finger(2, [0.6, 0.3]))
    await act(async () => {})
    expect(PatchSearch.prototype.find).not.toHaveBeenCalled()
  })
})

describe('a spot of a photo', () => {
  it('is chosen by a tap on its dot, while a stroke from there is another one', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2), spotAt(0.6, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    expect(chosen(editor)).toBeUndefined()
    await draw(editor, [0.605, 0.2])
    expect(chosen(editor)).toBe(named(2))
    expect(PatchSearch.prototype.find).not.toHaveBeenCalled()
    await draw(editor, [0.2, 0.2], [0.2, 0.4])
    expect((await saved(user, editor, calls)).edit.retouch).toHaveLength(3)
  })

  it('has its source dragged in one step, which is looked at afterwards', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2)))
    vi.mocked(PatchSearch.prototype.misfit).mockResolvedValue(undefined)
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    await draw(editor, [0.3, 0.2], [0.35, 0.3], [0.4, 0.4])
    expect(says(editor, m.edit_spot_poor())).toBe(true)
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.retouch?.[0].pieces).toEqual([{ points: [[0.2, 0.2]], from: near(0.2, 0.2) }])
    expect(steps).toHaveLength(1)
    expect(PatchSearch.prototype.misfit).toHaveBeenCalledExactlyOnceWith(edit.retouch?.[0], [])
  })

  it('shows something else where it is dragged to', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2), spotAt(0.6, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    await draw(editor, [0.2, 0.2], [0.2, 0.3], [0.2, 0.5])
    expect(chosen(editor)).toBe(named(1))
    const { retouch } = (await saved(user, editor, calls)).edit
    expect(retouch?.map(({ pieces }) => pieces[0].points)).toEqual([[near(0.2, 0.5)], [[0.6, 0.2]]])
  })

  it('becomes larger with what it shows, or with something else where that has no room', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    expect(sizeOf(editor).value).toBe('51')
    await user.keyboard('.')
    expect(sizeOf(editor).value).toBe('56')
    await act(async () => {})
    expect(PatchSearch.prototype.find).not.toHaveBeenCalled()
    vi.mocked(PatchSearch.prototype.misfit).mockResolvedValue(undefined)
    await user.keyboard('.')
    await act(async () => {})
    expect(PatchSearch.prototype.find).toHaveBeenCalledOnce()
    // The next one is as large.
    await draw(editor, [0.6, 0.5])
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.retouch?.map(({ radius }) => radius)).toEqual([radiusOfSize(61), radiusOfSize(61)])
    expect(steps).toHaveLength(2)
  })

  it('copies when it is to, as the next ones do', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    await user.click(button(editor, m.edit_spot_copy()))
    await draw(editor, [0.6, 0.5])
    expect(pressed(editor, m.edit_spot_copy())).toBe('true')
    expect((await saved(user, editor, calls)).edit.retouch?.map(({ copies }) => copies)).toEqual([true, true])
  })

  it('goes by its button or by key, and comes back', async () => {
    api(withSpotsOf(spotAt(0.2, 0.2), spotAt(0.6, 0.2), spotAt(0.4, 0.4)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    expect(within(editor).queryByRole('button', { name: m.edit_spot_delete() })).toBeNull()
    await draw(editor, [0.6, 0.2])
    await user.click(button(editor, m.edit_spot_delete()))
    expect(dots(editor)).toHaveLength(2)
    expect(chosen(editor)).toBeUndefined()
    await draw(editor, [0.2, 0.2])
    await user.keyboard('{Delete}')
    expect(dots(editor)).toHaveLength(1)
    await user.keyboard('{Control>}zz{/Control}')
    expect(dots(editor)).toHaveLength(3)
  })

  it('is reached, moved and removed without a pointer', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2), spotAt(0.6, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    const [first] = dots(editor)
    act(() => first.focus())
    expect(chosen(editor)).toBe(named(1))
    await user.keyboard('{ArrowDown}{Shift>}{ArrowDown}{/Shift}')
    expect(PatchSearch.prototype.misfit).toHaveBeenCalled()
    await user.tab()
    expect(chosen(editor)).toBe(named(2))
    await user.tab({ shift: true })
    await user.keyboard('{ArrowRight}')
    const [moved] = dots(editor)
    expect(moved.getAttribute('aria-valuetext')).toBe(
      m.edit_spot_source({ position: m.edit_crop_position({ left: 30, top: 33 }) }),
    )
    await user.keyboard('{Delete}')
    expect(dots(editor)).toHaveLength(1)
    expect(chosen(editor)).toBe(named(1))
    expect((await saved(user, editor, calls)).edit.retouch).toEqual([spotAt(0.6, 0.2)])
  })
})

describe('the marks of the spots', () => {
  it('go with the eye, when neither they nor their spots can be taken', async () => {
    const calls = api(withSpotsOf(spotAt(0.2, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await draw(editor, [0.2, 0.2])
    expect(editor.querySelectorAll('svg g polyline').length).toBeGreaterThan(0)
    await user.click(button(editor, m.edit_spot_show()))
    expect(pressed(editor, m.edit_spot_show())).toBe('false')
    expect(editor.querySelectorAll('svg g polyline')).toHaveLength(0)
    await draw(editor, [0.2, 0.2], [0.2, 0.4])
    expect((await saved(user, editor, calls)).edit.retouch?.[0]).toEqual(spotAt(0.2, 0.2))
  })

  it('come back for one whose source should be moved', async () => {
    api(withSpotsOf(spotAt(0.2, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    await user.click(button(editor, m.edit_spot_show()))
    await draw(editor, [0.6, 0.2])
    expect(pressed(editor, m.edit_spot_show())).toBe('false')
    vi.mocked(PatchSearch.prototype.find).mockImplementation(async (stroke) => ({ ...patches(stroke), misfit: 0.1 }))
    await draw(editor, [0.6, 0.5])
    expect(pressed(editor, m.edit_spot_show())).toBe('true')
  })

  it('are away while the photo is compared', async () => {
    api(withSpotsOf(spotAt(0.2, 0.2), spotAt(0.6, 0.2)))
    const { user } = renderApp('/photos/a')
    const editor = await openTool(user)
    expect(vi.mocked(withRetouch).mock.lastCall?.[1].retouch).toHaveLength(2)
    await user.click(button(editor, m.edit_compare_retouch()))
    expect(dots(editor)).toHaveLength(0)
    expect(says(editor, m.edit_without_retouch())).toBe(true)
    await user.click(button(editor, m.edit_compare_retouch()))
    expect(dots(editor)).toHaveLength(2)
    // Elsewhere they belong to the photo.
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    await user.click(button(editor, m.edit_compare_colour()))
    expect(says(editor, m.edit_without_colour())).toBe(true)
  })
})
