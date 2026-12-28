import { render, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'

import type { Adjustments, PhotoEdit } from '@/lib/api/schema.gen'
import { finish } from '@/lib/color/finish'
import type { Piece } from '@/lib/color/painter'
import { cropOf, type Draft, draftOf, type Rect, UNEDITED, WHOLE } from '@/lib/photo-edit'

import { GrainLayer } from './grain-layer'

const SIZE = { width: 3000, height: 2000 }
const PHOTO: Piece = { picture: document.createElement('canvas'), area: WHOLE }

/** What the layer shows, from the first picture on. */
let shown: ImageData[] = []
const drawImage = vi.fn()

const grey = (width: number, height: number) =>
  new ImageData(new Uint8ClampedArray(4 * width * height).fill(120), width, height)

beforeEach(() => {
  shown = []
  drawImage.mockClear()
  const context = {
    translate: () => {},
    transform: () => {},
    drawImage,
    getImageData: (_left: number, _top: number, width: number, height: number) => grey(width, height),
    putImageData: (picture: ImageData) => shown.push(picture),
  }
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never)
})

afterEach(() => vi.restoreAllMocks())

/** Over `rect`, or all that the crop leaves, whose longer side has so many pixels. */
const over = (photo: Piece, draft: Draft, side: number, rect: Rect = cropOf(draft, SIZE)) => (
  <GrainLayer
    photo={photo}
    draft={draft}
    size={SIZE}
    sight={{ rect, scale: side / Math.max(rect.width, rect.height) }}
  />
)
const layer = (adjustments: Adjustments, side = 60, rect?: Rect) =>
  over(PHOTO, draftOf({ ...UNEDITED, adjustments }, SIZE), side, rect)

function expected(adjustments: Adjustments, width: number, height: number) {
  const picture = grey(width, height)
  finish(picture, adjustments)
  return picture.data
}

test('shows the photo with its vignette and grain, as large as it lies on the page', async () => {
  const settings = { vignette: { amount: -50 }, grain: { amount: 60 } }
  const { rerender } = render(layer(settings))
  await waitFor(() => expect(shown).toHaveLength(2))
  const { vignette } = settings
  // The grain is only found once it is there.
  expect(shown.map(({ data }) => data)).toEqual([expected({ vignette }, 60, 40), expected(settings, 60, 40)])
  expect([shown[1].width, shown[1].height]).toEqual([60, 40])

  rerender(layer(settings, 90))
  // Until the grain is found for that size the picture before is stretched.
  await waitFor(() => expect(shown).toHaveLength(3))
  expect(shown[2].data).toEqual(expected(settings, 90, 60))
})

test('is no finer than a preview from the server', async () => {
  render(layer({ grain: { amount: 60, size: 100 } }, 5000))
  await waitFor(() => expect(shown).toHaveLength(2))
  expect(shown[1].width).toBe(2048)
})

test('keeps the last grain until that of another size is found', async () => {
  const { rerender } = render(layer({ grain: { amount: 60 } }))
  await waitFor(() => expect(shown).toHaveLength(2))
  rerender(layer({ grain: { amount: 60, size: 60 } }))
  rerender(layer({ grain: { amount: 60, size: 90 } }))
  expect(shown.at(-1)?.data).toEqual(expected({ grain: { amount: 60 } }, 60, 40))
  await waitFor(() => expect(shown.at(-1)?.data).toEqual(expected({ grain: { amount: 60, size: 90 } }, 60, 40)))
})

test('cuts the photo again only when it, the crop or the size on the page changed', async () => {
  const settings = { grain: { amount: 60 } }
  const { rerender } = render(layer(settings))
  await waitFor(() => expect(shown).toHaveLength(2))
  rerender(layer({ grain: { amount: 30 }, vignette: { amount: -50 }, exposure: 1 }))
  await waitFor(() => expect(shown).toHaveLength(3))
  expect(drawImage).toHaveBeenCalledTimes(1)
  rerender(layer({ grain: { amount: 30 }, vignette: { amount: -50 }, exposure: 1, noise: 20 }))
  expect(shown).toHaveLength(3)

  const cropped = { ...UNEDITED, crop: { left: 0, top: 0, width: 0.5, height: 0.5 }, adjustments: settings }
  const other = (photo: Piece, edit: PhotoEdit) => over(photo, draftOf(edit, SIZE), 60)
  rerender(other(PHOTO, cropped))
  expect(drawImage).toHaveBeenCalledTimes(2)
  rerender(other({ ...PHOTO }, cropped))
  expect(drawImage).toHaveBeenCalledTimes(3)
})

test('draws only what shows of an enlarged photo, with the vignette and grain that are there', async () => {
  const settings = { vignette: { amount: -80 }, grain: { amount: 60 } }
  const { container, rerender } = render(layer(settings))
  await waitFor(() => expect(shown).toHaveLength(2))
  const canvas = container.querySelector('canvas')
  expect(canvas?.style).toMatchObject({ left: '0%', top: '0%', width: '100%', height: '100%' })

  // The lower right quarter in as many pixels as all of it had.
  rerender(layer(settings, 60, { left: 1500, top: 1000, width: 1500, height: 1000 }))
  await waitFor(() => expect(shown).toHaveLength(3))
  const whole = expected(settings, 120, 80)
  const quarter = Array.from({ length: 40 }, (_, row) => {
    const start = 4 * ((row + 40) * 120 + 60)
    return [...whole.subarray(start, start + 4 * 60)]
  }).flat()
  expect([shown[2].width, shown[2].height]).toEqual([60, 40])
  expect([...shown[2].data]).toEqual(quarter)
  expect(canvas?.style).toMatchObject({ left: '50%', top: '50%', width: '50%', height: '50%' })
})
