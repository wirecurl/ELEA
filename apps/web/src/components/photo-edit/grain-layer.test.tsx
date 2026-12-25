import { render, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'

import type { Adjustments } from '@/lib/api/schema.gen'
import { finish } from '@/lib/color/finish'
import { draftOf, UNEDITED } from '@/lib/photo-edit'

import { GrainLayer } from './grain-layer'

const SIZE = { width: 3000, height: 2000 }
const PHOTO = { canvas: document.createElement('canvas') }

/** What the layer shows, from the first picture on. */
let shown: ImageData[] = []

const grey = (width: number, height: number) =>
  new ImageData(new Uint8ClampedArray(4 * width * height).fill(120), width, height)

beforeEach(() => {
  shown = []
  const context = {
    translate: () => {},
    transform: () => {},
    drawImage: () => {},
    getImageData: (_left: number, _top: number, width: number, height: number) => grey(width, height),
    putImageData: (picture: ImageData) => shown.push(picture),
  }
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never)
})

afterEach(() => vi.restoreAllMocks())

const layer = (adjustments: Adjustments, side = 60) => (
  <GrainLayer photo={PHOTO} draft={draftOf({ ...UNEDITED, adjustments }, SIZE)} size={SIZE} shown={side} />
)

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
  await waitFor(() => expect(shown).toHaveLength(4))
  expect(shown.slice(2).map(({ data }) => data)).toEqual([expected({ vignette }, 90, 60), expected(settings, 90, 60)])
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
