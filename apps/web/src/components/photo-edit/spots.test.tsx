import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, screen, waitFor, within } from '@testing-library/react'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { PhotoEdit, RetouchSpot } from '@/lib/api/schema.gen'
import type { Sight } from '@/lib/close-up'
import type { Source } from '@/lib/color/painter'
import { draftOf, UNEDITED } from '@/lib/photo-edit'
import { type Drawn, drawRetouch, withRetouch } from '@/lib/retouch/retouched'
import { m } from '@/paraglide/messages'
import { commandsIn } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, openCrop, openEditor, save } from '@/test/photo-editor'

import { useCloseUp, useCut } from './use-close-up'
import { useFullPhoto } from './use-full-photo'

vi.mock('@/lib/retouch/retouched')

const SPOT: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }
const spotted: PhotoEdit = { ...UNEDITED, retouch: [SPOT] }

editorEnvironment()
beforeEach(() => {
  vi.mocked(withRetouch).mockReset()
  vi.mocked(drawRetouch).mockReset()
})

/** The picture with the spots is the one of the photo itself; the previews are of a small copy of it. */
const ofPhoto = (draw: () => Promise<Source>) =>
  vi
    .mocked(withRetouch)
    .mockImplementation(async (source) => (source instanceof HTMLImageElement ? ((await draw()) as never) : source))

describe('the spots of a photo in the editor', () => {
  it('follow the photo, which shows as it is until they are drawn', async () => {
    api(edited({ settings: spotted }))
    const picture = document.createElement('canvas')
    let drawn: (picture: Source) => void = () => {}
    ofPhoto(() => new Promise((resolve) => (drawn = resolve)))
    const { user } = renderApp('/photos/a')
    const editor = await openCrop(user)
    expect(editor.contains(picture)).toBe(false)
    await act(async () => drawn(picture))
    await waitFor(() => expect(editor.contains(picture)).toBe(true))

    // The original has none, but without its light and colour the photo still has them.
    await user.click(within(editor).getByRole('button', { name: m.edit_compare() }))
    expect(editor.contains(picture)).toBe(false)
    await user.click(within(editor).getByRole('tab', { name: m.edit_light() }))
    expect(editor.contains(picture)).toBe(true)
  })

  it('stay as they are when something else is changed', async () => {
    const calls = api(edited({ settings: spotted }))
    ofPhoto(() => Promise.resolve(document.createElement('canvas')))
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('r')
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({ edit: { quarterTurns: 1, retouch: [SPOT] } })
  })

  it('are said to be missing when they cannot be drawn', async () => {
    api(edited({ settings: spotted }))
    ofPhoto(() => Promise.reject(new Error('gone')))
    const { user } = renderApp('/photos/a')
    await openEditor(user)
    expect(await screen.findByText(m.error_unexpected())).toBeTruthy()
  })
})

describe('the spots of an enlarged photo', () => {
  const SIZE = { width: 6000, height: 4000 }
  const PREVIEW = { width: 2048, height: 1365 }
  const view = { left: 0, top: 0, ...SIZE }
  const sightAt = (left: number): Sight => ({ rect: { left, top: 1000, width: 600, height: 400 }, scale: 1 })

  beforeEach(() => {
    vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
      return { canvas: this, drawImage: () => {} } as never
    })
  })

  const drawn = (spots: RetouchSpot[], picture: HTMLCanvasElement): Drawn => ({ spots, healed: picture, picture })
  const FILE = { mimeType: 'image/jpeg', url: '/file', jpeg: '/jpeg' }
  const queryClient = new QueryClient()
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  )

  const closeUp = (retouch: RetouchSpot[]) =>
    renderHook(
      ({ sight, spots }) => {
        const draft = draftOf({ ...UNEDITED, retouch: spots }, SIZE)
        const { cut } = useCut(sight, view, draft, SIZE, PREVIEW)
        return useCloseUp(useFullPhoto(FILE, cut !== undefined, SIZE), cut, draft, SIZE, 'srgb')
      },
      { initialProps: { sight: sightAt(0), spots: retouch }, wrapper },
    )

  it('are in the piece before that shows, and the last one stays meanwhile', async () => {
    const done: ((drawn: Drawn) => void)[] = []
    const picture = document.createElement('canvas')
    vi.mocked(drawRetouch).mockImplementation(() => new Promise((resolve) => done.push(resolve)))
    const spots = [SPOT]
    const { result, rerender } = closeUp(spots)
    await waitFor(() => expect(done).toHaveLength(1))
    expect(result.current).toMatchObject({ piece: undefined, state: 'loading' })
    expect(vi.mocked(drawRetouch).mock.calls[0]).toEqual([
      expect.objectContaining({ size: SIZE, within: expect.objectContaining({ left: 0, top: 940 }) }),
      { retouch: spots, eyes: [] },
      undefined,
    ])
    await act(async () => done[0](drawn(spots, picture)))
    expect(result.current.state).toBe('loaded')
    const first = result.current.piece
    expect(first?.area.top).toBeCloseTo(940 / 4000)

    rerender({ sight: sightAt(3000), spots })
    await waitFor(() => expect(done).toHaveLength(2))
    expect(result.current).toMatchObject({ piece: first, state: 'loading' })
    await act(async () => done[1](drawn(spots, picture)))
    expect(result.current.piece?.area.left).toBeCloseTo(2910 / 6000)
  })

  it('that change are drawn on the piece there is, one after the other', async () => {
    const done: ((drawn: Drawn) => void)[] = []
    vi.mocked(drawRetouch).mockImplementation(() => new Promise((resolve) => done.push(resolve)))
    const listAt = (x: number) => [{ ...SPOT, pieces: [{ points: [[x, 0.3]], from: [0.1, 0] }] }]
    const sight = sightAt(0)
    const lists = [0.1, 0.2, 0.3].map(listAt)
    const { rerender } = closeUp(lists[0])
    await waitFor(() => expect(done).toHaveLength(1))
    // Nobody waits any longer for the second.
    rerender({ sight, spots: lists[1] })
    rerender({ sight, spots: lists[2] })
    const picture = document.createElement('canvas')
    await act(async () => done[0](drawn(lists[0], picture)))
    await waitFor(() => expect(done).toHaveLength(2))
    const [first, second] = vi.mocked(drawRetouch).mock.calls
    expect(second).toEqual([
      first[0],
      { retouch: lists[2], eyes: [] },
      expect.objectContaining({ spots: lists[0], picture }),
    ])
  })

  it('leave the preview when they cannot be drawn', async () => {
    vi.mocked(drawRetouch).mockRejectedValue(new Error('gone'))
    const { result } = closeUp([SPOT])
    await waitFor(() => expect(result.current).toMatchObject({ piece: undefined, state: 'failed' }))
  })

  it('do not hold up a photo that has none', async () => {
    const { result } = closeUp([])
    await waitFor(() => expect(result.current.state).toBe('loaded'))
    expect(result.current.piece).toBeDefined()
    expect(drawRetouch).not.toHaveBeenCalled()
  })
})
