import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import { drawDetailed } from './detailed'
import { requestDetail } from './requests'

vi.mock('./requests')

const amounts = { sharpness: 50, radius: 1, protection: 30, noise: 20, colorNoise: 0 }
const putImageData = vi.fn()
const getImageData = vi.fn((_left: number, _top: number, width: number, height: number) => new ImageData(width, height))

beforeEach(() => {
  putImageData.mockReset()
  getImageData.mockClear()
  vi.mocked(requestDetail)
    .mockReset()
    .mockImplementation(async ({ picture }) => new Uint8ClampedArray(picture.data.length))
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => ({ putImageData, getImageData }) as never,
  )
})
afterEach(() => vi.restoreAllMocks())

const picture = (width: number, height: number) => Object.assign(document.createElement('canvas'), { width, height })

it('reads some more than it draws, and lays only that down', async () => {
  const within = { left: 100, top: 90, width: 200, height: 100 }
  const drawn = await drawDetailed(picture(1000, 200), within, amounts, 0.5)
  expect([drawn.width, drawn.height]).toEqual([200, 100])
  expect(getImageData).toHaveBeenCalledExactlyOnceWith(32, 16, 332, 184)
  const request = expect.objectContaining({ ...amounts, scale: 0.5 })
  expect(requestDetail).toHaveBeenCalledExactlyOnceWith(request)
  expect(putImageData).toHaveBeenCalledExactlyOnceWith(expect.any(ImageData), -68, -74, 68, 74, 200, 100)
})

it('draws a large picture in parts that lie side by side', async () => {
  const size = { width: 1000, height: 1600 }
  await drawDetailed(picture(size.width, size.height), { left: 0, top: 0, ...size }, amounts, 1)
  const parts = putImageData.mock.calls.map(([, left, top, x, y, width, height]) => [left + x, top + y, width, height])
  expect(parts).toEqual([
    [0, 0, 768, 768],
    [768, 0, 232, 768],
    [0, 768, 768, 768],
    [768, 768, 232, 768],
    [0, 1536, 768, 64],
    [768, 1536, 232, 64],
  ])
  for (const [left, top] of getImageData.mock.calls) expect([left % 16, top % 16]).toEqual([0, 0])
})

it('fails when a part does', async () => {
  vi.mocked(requestDetail).mockRejectedValueOnce(new Error('gone'))
  const within = { left: 0, top: 0, width: 1000, height: 10 }
  await expect(drawDetailed(picture(1000, 10), within, amounts, 1)).rejects.toThrow('gone')
})
