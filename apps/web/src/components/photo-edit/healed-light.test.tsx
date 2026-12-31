import { QueryClient } from '@tanstack/react-query'
import { render, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'

import type { PhotoEdit } from '@/lib/api/schema.gen'
import { requestLut } from '@/lib/color/luts'
import { UNEDITED } from '@/lib/photo-edit'
import { type SensorLight, sensorLightQuery } from '@/lib/relight/light'
import { requestSpots } from '@/lib/retouch/requests'
import { withRetouch } from '@/lib/retouch/retouched'
import { editorEnvironment, photo } from '@/test/photo-editor'
import { detail } from '@/test/timeline'

import { drawEdit } from './draw-edit'
import { EditPreview } from './edit-preview'
import { useLut } from './use-lut'
import { useWithRetouch } from './use-with-retouch'

vi.mock('@/lib/color/luts')
vi.mock('@/lib/retouch/requests')
vi.mock('@/lib/wide-preview')

editorEnvironment()

const canvas = () => Object.assign(document.createElement('canvas'), { width: 40, height: 30 })
const edit: PhotoEdit = {
  ...UNEDITED,
  adjustments: { temperature: 60 },
  retouch: [{ radius: 0.01, pieces: [{ points: [[0.5, 0.3]], from: [0.1, 0] }] }],
  raw: 1,
}
let light: SensorLight

beforeEach(() => {
  light = { picture: canvas(), rendering: {} }
  vi.mocked(requestLut).mockReset().mockResolvedValue(undefined)
  vi.mocked(requestSpots).mockReset().mockResolvedValue([])
  vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: vi.fn() } as never)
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
})

const ways: [string, (edit: PhotoEdit) => Promise<unknown>][] = [
  [
    'the editor',
    async (settings) => {
      const picture = await withRetouch(canvas(), settings)
      renderHook(() => useLut('a', settings, picture, light))
    },
  ],
  [
    'a small picture of an edit',
    async (settings) =>
      render(
        <EditPreview
          source={{ assetId: 'a', picture: canvas(), size: { width: 40, height: 30 }, light }}
          edit={settings}
        />,
      ),
  ],
  [
    'the picture until the one of the server is there',
    (settings) => {
      const [jpeg] = detail(photo).resources
      const asset = detail(photo, {
        resources: [jpeg, { ...jpeg, id: 'raw', role: 'alternatePhoto', cameraRaw: true }],
      })
      const queryClient = new QueryClient()
      queryClient.setQueryData(sensorLightQuery(asset, jpeg.id).queryKey, light)
      return drawEdit(asset, settings, false, queryClient)
    },
  ],
]

it.each(ways)('has the spots of the photo in the light, too: %s', async (_, draw) => {
  await draw(edit)
  await waitFor(() => expect(requestLut).toHaveBeenCalled())
  const under = vi.mocked(requestLut).mock.calls[0][5]
  expect(under?.rendering).toBe(light.rendering)
  expect(under?.picture).toBeInstanceOf(HTMLCanvasElement)
  expect(under?.picture).not.toBe(light.picture)
})

it.each(ways)('draws no spots into light that is not used: %s', async (_, draw) => {
  await draw({ ...edit, raw: undefined })
  await waitFor(() => expect(requestLut).toHaveBeenCalled())
  expect(vi.mocked(requestLut).mock.calls[0][5]).toBeUndefined()
  expect(requestSpots).toHaveBeenCalledOnce()
})

it('heals the light along with the photo, so that a dragged spot waits for neither', async () => {
  const pictures = [canvas(), light.picture]
  const retouch = edit.retouch ?? []
  const waiting = vi.mocked(requestSpots).mockReturnValue(new Promise(() => {}))
  renderHook(() => useWithRetouch(pictures[0], retouch, [], light))
  await waitFor(() => expect(waiting).toHaveBeenCalledTimes(2))
})
