import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, fireEvent, renderHook, screen, waitFor, within } from '@testing-library/react'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import { NO_EYES } from '@/lib/retouch/eyes'
import { withRetouch } from '@/lib/retouch/retouched'
import { holdsWide, loadWidePreview } from '@/lib/wide-preview'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, editorEnvironment, openEditor } from '@/test/photo-editor'

import { useWidePreview } from './use-wide-preview'
import { useWithRetouch } from './use-with-retouch'

vi.mock('@/lib/wide-preview')
vi.mock('@/lib/retouch/retouched')

const PATH = 'GET /api/assets/a/unedited/preview?v=a-r'
const made = () => json(206, {})

beforeEach(() => {
  vi.mocked(holdsWide).mockReset().mockReturnValue(true)
  vi.mocked(loadWidePreview).mockReset()
  vi.mocked(withRetouch).mockReset()
})

describe('the preview in all colours', () => {
  /** Opens a photo whose preview is loaded when `load` is called. */
  function opened(answer: () => Response = made) {
    const calls = mockApi({ [PATH]: answer })
    const canvas = document.createElement('canvas')
    let load: (canvas: HTMLCanvasElement | undefined) => void = () => {}
    vi.mocked(loadWidePreview).mockImplementation(() => new Promise((resolve) => (load = resolve)))
    const queryClient = new QueryClient()
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    )
    const { result, unmount } = renderHook(() => useWidePreview('a', 'a-r'), { wrapper })
    const isAsked = () => waitFor(() => expect(loadWidePreview).toHaveBeenCalledOnce(), { timeout: 3000 })
    return { calls, canvas, result, unmount, isAsked, load: (found = canvas) => act(async () => load(found)) }
  }

  it('is there once the server has made it', async () => {
    let asked = 0
    const { canvas, result, isAsked, load } = opened(() => (++asked === 1 ? apiError(404, 'not_ready') : made()))
    await isAsked()
    expect(vi.mocked(loadWidePreview).mock.calls[0][0]).toBe('/api/assets/a/unedited/preview?v=a-r')
    expect(result.current).toBeUndefined()
    await load()
    expect(result.current).toBe(canvas)
  })

  it.each([
    ['a photo in sRGB', () => empty(204)],
    ['a server that makes none', () => apiError(404, 'not_found')],
    ['a server that cannot make one', () => apiError(404, 'rendition_unavailable')],
  ])('is not there for %s, which is asked once', async (_, answer) => {
    const { calls, result } = opened(answer)
    await waitFor(() => expect(calls).toHaveLength(1))
    await new Promise((resolve) => setTimeout(resolve, 700))
    expect(calls).toHaveLength(1)
    expect(loadWidePreview).not.toHaveBeenCalled()
    expect(result.current).toBeUndefined()
  })

  it('is not asked for where canvases have only sRGB', async () => {
    vi.mocked(holdsWide).mockReturnValue(false)
    const { calls, result } = opened()
    await new Promise((resolve) => setTimeout(resolve, 400))
    expect(calls).toEqual([])
    expect(result.current).toBeUndefined()
  })

  it.each([
    ['a pointer', { pointerId: 3 }, fireEvent.pointerDown, fireEvent.pointerUp],
    ['a pointer that the browser takes', { pointerId: 3 }, fireEvent.pointerDown, fireEvent.pointerCancel],
    ['a key', { code: 'ArrowRight' }, fireEvent.keyDown, fireEvent.keyUp],
  ])('waits for %s to be let go', async (_, held, down, up) => {
    const { canvas, result, isAsked, load } = opened()
    await isAsked()
    down(document.body, held)
    await load()
    expect(result.current).toBeUndefined()
    // The focus moves with what is held, and another one ends.
    fireEvent.blur(document.body)
    up(document.body, 'code' in held ? { code: 'Tab' } : { pointerId: 4 })
    expect(result.current).toBeUndefined()
    up(document.body, held)
    expect(result.current).toBe(canvas)
  })

  it('waits for what is held since before the server had it', async () => {
    let asked = 0
    const { canvas, result, isAsked, load } = opened(() => (++asked === 1 ? apiError(404, 'not_ready') : made()))
    fireEvent.pointerDown(document.body, { pointerId: 1 })
    await isAsked()
    await load()
    expect(result.current).toBeUndefined()
    fireEvent.pointerUp(document.body, { pointerId: 1 })
    expect(result.current).toBe(canvas)
  })

  it('does not wait for what another window got the end of', async () => {
    const { canvas, result, isAsked, load } = opened()
    await isAsked()
    fireEvent.keyDown(document.body, { code: 'AltLeft' })
    fireEvent.blur(window)
    await load()
    expect(result.current).toBe(canvas)
  })

  it('is no longer waited for when the editor closes', async () => {
    const { unmount, isAsked } = opened()
    await isAsked()
    const signal = vi.mocked(loadWidePreview).mock.calls[0][1]
    expect(signal?.aborted).toBe(false)
    unmount()
    expect(signal?.aborted).toBe(true)
  })
})

it('has spots at every moment while it takes the place of the usual one', async () => {
  const spots: RetouchSpot[] = [{ radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }]
  const [narrow, wide] = [new Image(), document.createElement('canvas')]
  const drawn = new Map<Source, (picture: Source) => void>()
  vi.mocked(withRetouch).mockImplementation(
    (source) => new Promise((resolve) => drawn.set(source, resolve as (picture: Source) => void)),
  )
  const { result, rerender } = renderHook((image: Source) => useWithRetouch(image, spots, NO_EYES), {
    initialProps: narrow as Source,
  })
  expect(result.current).toBe(narrow)
  const [first, second] = [document.createElement('canvas'), document.createElement('canvas')]
  await act(async () => drawn.get(narrow)?.(first))
  expect(result.current).toBe(first)
  rerender(wide)
  expect(result.current).toBe(first)
  await act(async () => drawn.get(wide)?.(second))
  expect(result.current).toBe(second)
})

describe('the editor', () => {
  editorEnvironment()

  it('says nothing of a server that makes no preview in all colours', async () => {
    const calls = api(null, { [PATH]: () => apiError(404, 'not_found') })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const asked = () => calls.filter(({ path }) => path.includes('/unedited/')).length
    await waitFor(() => expect(asked()).toBe(1))
    await user.keyboard('r')
    await waitFor(() =>
      expect(within(editor).getByRole('button', { name: m.ui_save() }).hasAttribute('disabled')).toBe(false),
    )
    expect(asked()).toBe(1)
    expect(document.querySelector('[data-sonner-toast]')).toBeNull()
    expect(screen.queryByText(m.error_unexpected())).toBeNull()
  })
})
