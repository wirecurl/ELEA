import { QueryClient } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'

import type { PhotoEdit } from '@/lib/api/schema.gen'
import * as painter from '@/lib/color/painter'
import { UNEDITED } from '@/lib/photo-edit'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
import { openMasks } from '@/test/editor-masks'
import { api, edited, editorEnvironment, openEditor, photo, pixels } from '@/test/photo-editor'
import { detail } from '@/test/timeline'

import { drawEdit } from './draw-edit'
import { EditPreview } from './edit-preview'

vi.mock('@/lib/subjects')

editorEnvironment()

const map = '0a'.repeat(32)
const settings: PhotoEdit = { ...UNEDITED, masks: [{ subject: { map }, adjustments: { exposure: -1 } }] }
const subject = { width: 1, height: 1, cells: Uint8Array.of(255) }

/** Has every canvas be of one grey. */
function drawOnCanvases() {
  const putImageData = vi.fn()
  const known: Record<string, unknown> = {
    putImageData,
    getImageData: (_left: number, _top: number, width: number, height: number) =>
      new ImageData(new Uint8ClampedArray(4 * width * height).fill(120), width, height),
    createImageData: (width: number, height: number) => new ImageData(width, height),
  }
  const context = new Proxy(known, { get: (all, name) => all[String(name)] ?? (() => undefined), set: () => true })
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    (kind) => (kind === '2d' ? context : null) as never,
  )
  return putImageData
}

beforeEach(() => {
  vi.mocked(loadSubject).mockReset().mockRejectedValue(new Error('404'))
  vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
  vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(60)
  vi.spyOn(HTMLImageElement.prototype, 'naturalHeight', 'get').mockReturnValue(40)
})

it('is said in the editor in place of light and colour, and can be tried again', async () => {
  drawOnCanvases()
  const draw = vi.fn(() => true)
  const made = { canvas: document.createElement('canvas'), take: () => undefined, draw, dispose: () => undefined }
  vi.spyOn(painter, 'painterFor').mockReturnValue(made)
  api(edited({ settings }))
  const { user } = renderApp('/photos/a')
  const editor = await openEditor(user)
  await waitFor(() => expect(pixels(editor)).toBe(m.edit_subject_missing()))
  expect(draw).not.toHaveBeenCalled()

  vi.mocked(loadSubject).mockResolvedValue(subject)
  await user.click(within(editor).getByRole('button', { name: m.error_retry() }))
  await waitFor(() => expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 })))
  expect(loadSubject).toHaveBeenLastCalledWith('a', map)
  expect(draw).toHaveBeenCalled()
  expect(screen.queryByRole('button', { name: m.error_retry() })).toBeNull()
})

it('leaves the masks to be seen in their list', async () => {
  api(edited({ settings: { ...settings, masks: [{ ...settings.masks?.[0], inverted: true }] } }))
  const { user } = renderApp('/photos/a')
  const editor = await openMasks(user)
  const name = m.edit_mask_name({ kind: m.edit_mask_background(), number: 1 })
  expect(within(within(editor).getByRole('list', { name: m.edit_masks() })).getByRole('button').textContent).toBe(name)
  expect(within(editor).getByRole('region', { name })).toBeTruthy()
})

it('leaves a small picture of the edit empty, and the photo until the picture of the server is there', async () => {
  const put = drawOnCanvases()
  const source = {
    assetId: 'a',
    picture: Object.assign(document.createElement('canvas'), { width: 40, height: 30 }),
    size: { width: 40, height: 30 },
  }
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      disconnect = vi.fn()
      observe = () => this.#seen([{ isIntersecting: true }])
      readonly #seen: (entries: { isIntersecting: boolean }[]) => void
      constructor(seen: (entries: { isIntersecting: boolean }[]) => void) {
        this.#seen = seen
      }
    },
  )
  const { rerender } = render(<EditPreview source={source} edit={settings} />)
  await waitFor(() => expect(loadSubject).toHaveBeenCalledOnce())
  await new Promise((resolve) => setTimeout(resolve, 50))
  expect(put).not.toHaveBeenCalled()
  expect(await drawEdit(detail(photo), settings, false, new QueryClient())).toBeUndefined()

  vi.mocked(loadSubject).mockResolvedValue(subject)
  rerender(<EditPreview source={{ ...source }} edit={settings} />)
  await waitFor(() => expect(put).toHaveBeenCalled())
})
