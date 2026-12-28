import { act, fireEvent, renderHook, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
import { api, editorEnvironment, openEditor, type User } from '@/test/photo-editor'

import { useMagnifier } from './use-magnifier'

editorEnvironment()

/** What becomes of the file of the photo, which is not there yet. */
let decoded: { done: () => void; fail: () => void } | undefined
beforeEach(() => {
  decoded = undefined
  vi.spyOn(HTMLImageElement.prototype, 'decode').mockImplementation(
    () => new Promise((resolve, reject) => (decoded = { done: resolve, fail: () => reject(new Error('gone')) })),
  )
})
afterEach(() => vi.useRealTimers())

const magnifier = () => document.querySelector<HTMLElement>('[data-magnifier]')
const isShown = () => magnifier() !== null && !magnifier()?.parentElement?.classList.contains('opacity-0')
const stage = () => {
  const element = document.querySelector('img[src*="unedited"]')?.closest<HTMLElement>('.bg-viewer')
  if (!element) throw new Error('no stage')
  return element
}
const at = (clientX: number, clientY: number) => ({ pointerId: 1, button: 0, clientX, clientY })
const place = () => {
  const style = magnifier()?.previousElementSibling?.getAttribute('style')
  if (!style) throw new Error('nothing is enlarged')
  return style
}

async function openDetail(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_detail() }))
  const sliderOf = (name: string) => within(editor).findByRole('slider', { name })
  return { editor, sliderOf }
}
async function press(slider: HTMLElement) {
  act(() => slider.focus())
  fireEvent.keyDown(slider, { key: 'ArrowRight' })
  await waitFor(() => expect(isShown()).toBe(true))
}

describe('the magnifier in the editor', () => {
  it('shows while noise or sharpness are set, and none of the others brings it', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const { sliderOf } = await openDetail(user)
    fireEvent.keyDown(await sliderOf(m.edit_clarity()), { key: 'ArrowRight' })
    fireEvent.pointerDown(await sliderOf(m.edit_vignette()))
    expect(magnifier()).toBeNull()
    await press(await sliderOf(m.edit_noise()))
    // It is for the eyes only.
    expect(magnifier()?.closest('[aria-hidden]')).not.toBeNull()
    expect(within(stage()).queryByText(m.zoom_full_loading(), { ignore: '[aria-hidden] *' })).toBeNull()
  })

  it('goes a while after the last change, but not while a slider is held', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const { sliderOf } = await openDetail(user)
    const slider = await sliderOf(m.edit_sharpness())
    vi.useFakeTimers({ shouldAdvanceTime: true })
    fireEvent.pointerDown(slider)
    expect(isShown()).toBe(true)
    await act(() => vi.advanceTimersByTimeAsync(10_000))
    expect(isShown()).toBe(true)
    fireEvent.pointerUp(window)
    await act(() => vi.advanceTimersByTimeAsync(2000))
    expect(isShown()).toBe(true)
    await act(() => vi.advanceTimersByTimeAsync(2000))
    expect(isShown()).toBe(false)
  })

  it('is put elsewhere by a click on the photo, not by a drag', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const { sliderOf } = await openDetail(user)
    await press(await sliderOf(m.edit_noise()))
    const before = place()
    fireEvent.pointerDown(stage(), at(300, 300))
    fireEvent.pointerMove(stage(), at(340, 300))
    fireEvent.pointerUp(stage(), at(340, 300))
    expect(place()).toBe(before)
    fireEvent.pointerDown(stage(), at(200, 300))
    fireEvent.pointerUp(stage(), at(202, 300))
    expect(place()).not.toBe(before)
  })

  it('goes with a photo that shows every pixel, with the part it belongs to and while comparing', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const { editor, sliderOf } = await openDetail(user)
    await press(await sliderOf(m.edit_noise()))
    const compare = within(editor).getByRole('button', { name: m.edit_compare_colour() })
    // A tap switches to it, and another one back.
    fireEvent.pointerDown(compare, at(0, 0))
    fireEvent.pointerUp(compare, at(0, 0))
    expect(magnifier()).toBeNull()
    fireEvent.pointerDown(compare, at(0, 0))
    expect(magnifier()).not.toBeNull()
    fireEvent.doubleClick(stage(), at(500, 400))
    await waitFor(() => expect(magnifier()).toBeNull())
    await user.keyboard('0')
    await waitFor(() => expect(magnifier()).not.toBeNull())
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    expect(magnifier()).toBeNull()
  })

  it('says that the pixels are loading and when that fails, which leaves the slider as it is', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const { sliderOf } = await openDetail(user)
    const slider = await sliderOf(m.edit_noise())
    await press(slider)
    expect(magnifier()?.textContent).toBe(m.zoom_full_loading())
    vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(0)
    act(() => decoded?.fail())
    await waitFor(() => expect(magnifier()?.textContent).toBe(m.edit_magnifier_failed()))
    expect(slider).toHaveProperty('value', '1')
    fireEvent.keyDown(slider, { key: 'ArrowRight' })
    await waitFor(() => expect(slider).toHaveProperty('value', '2'))
  })

  it('shows the photo as before for as long as it is held, wherever the pointer comes up', () => {
    const { result } = renderHook(useMagnifier)
    act(() => result.current.peek())
    expect(result.current).toMatchObject({ before: true, state: 'shown' })
    act(() => void fireEvent.pointerUp(window))
    expect(result.current).toMatchObject({ before: false, state: 'shown' })
    act(() => result.current.peek())
    act(() => void fireEvent.blur(window))
    expect(result.current.before).toBe(false)
  })
})
