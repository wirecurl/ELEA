import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'

import { countAsWide, spaceOf } from '@/lib/color/source-space'

import { requestChanges, requestSpots } from './requests'
import { drawSpots, type Ground, withSpots } from './retouched'

vi.mock('./requests')

const spot = (x: number): RetouchSpot => ({ radius: 0.01, pieces: [{ points: [[x, 0.3]], from: [0.1, 0] }] })
const size = { width: 40, height: 30 }
const picture = () => Object.assign(document.createElement('canvas'), size)

const putImageData = vi.fn()
const drawImage = vi.fn()
const getImageData = vi.fn((_left: number, _top: number, width: number, height: number) => new ImageData(width, height))
beforeEach(() => {
  putImageData.mockReset()
  drawImage.mockReset()
  vi.mocked(requestChanges).mockReset().mockResolvedValue([])
  getImageData.mockClear()
  vi.mocked(requestSpots).mockReset().mockResolvedValue([])
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => ({ putImageData, getImageData, drawImage }) as never,
  )
})
afterEach(() => vi.restoreAllMocks())

const WITHIN = { left: 10, top: 10, width: 20, height: 10 }
const ground = (readBeyond: Ground['readBeyond'] = vi.fn()): Ground => ({
  size,
  within: WITHIN,
  picture: picture(),
  readBeyond,
})

it('takes the photo from the canvas as far as that has it, and draws at the place in it', async () => {
  const [inside, beyond] = [
    { left: 12, top: 11, width: 4, height: 3 },
    { left: 8, top: 11, width: 4, height: 3 },
  ]
  vi.mocked(requestSpots).mockImplementation(async (_, read) => [read(inside), read(beyond)])
  const readBeyond = vi.fn(() => new ImageData(4, 3))
  await drawSpots(ground(readBeyond), [spot(0.4)])
  expect(requestSpots).toHaveBeenCalledExactlyOnceWith({ spots: [spot(0.4)], size, within: WITHIN }, expect.anything())
  expect(getImageData).toHaveBeenCalledExactlyOnceWith(2, 1, 4, 3)
  expect(readBeyond).toHaveBeenCalledExactlyOnceWith(beyond)
  expect(putImageData.mock.calls.map(([, left, top]) => [left, top])).toEqual([
    [2, 1],
    [-2, 1],
  ])
})

it('goes on from the last picture, and draws the bare photo and its spots only where these changed', async () => {
  vi.mocked(requestChanges).mockResolvedValue([
    { left: 5, top: 12, width: 9, height: 4 },
    { left: 0, top: 0, width: 10, height: 30 },
  ])
  const part = { left: 11, top: 13, width: 2, height: 1 }
  vi.mocked(requestSpots).mockResolvedValue([{ area: part, data: new Uint8ClampedArray(8) }])
  const [bare, last] = [ground(), { spots: [spot(0.4)], picture: picture() }]
  await drawSpots(bare, [spot(0.3)], last)
  expect(requestChanges).toHaveBeenCalledExactlyOnceWith(size, last.spots, [spot(0.3)])
  const within = { left: 10, top: 12, width: 4, height: 4 }
  expect(vi.mocked(requestSpots).mock.calls.map(([drawing]) => drawing)).toEqual([{ spots: [spot(0.3)], size, within }])
  expect(drawImage.mock.calls).toEqual([
    [last.picture, 0, 0, 20, 10],
    [bare.picture, 0, 2, 4, 4, 0, 2, 4, 4],
  ])
  expect(putImageData.mock.calls.map(([, left, top]) => [left, top])).toEqual([[1, 3]])
})

it('leaves a photo in its space', async () => {
  const photos = [picture(), countAsWide(picture())]
  const drawn = await Promise.all(photos.map((source) => withSpots(source, [spot(0.4)])))
  expect(drawn.map(spaceOf)).toEqual(['srgb', 'display-p3'])
})

it('leaves a photo without spots as it is', async () => {
  const source = picture()
  await expect(withSpots(source, [])).resolves.toBe(source)
  await expect(withSpots(source, undefined)).resolves.toBe(source)
  expect(requestSpots).not.toHaveBeenCalled()
})

it('draws the same spots of a photo once, and makes another picture for others', async () => {
  const source = picture()
  const first = await withSpots(source, [spot(0.1)])
  expect(first).not.toBe(source)
  expect(await withSpots(source, [spot(0.2)])).not.toBe(first)
  expect(await withSpots(source, [spot(0.1)])).toBe(first)
  expect(requestChanges).toHaveBeenCalledExactlyOnceWith(size, [spot(0.1)], [spot(0.2)])
  // Of many only the last ones are kept.
  for (const x of [0.3, 0.4, 0.5, 0.6]) await withSpots(source, [spot(x)])
  expect(await withSpots(source, [spot(0.1)])).not.toBe(first)
})

it('tries again what failed', async () => {
  const source = picture()
  vi.mocked(requestSpots).mockRejectedValueOnce(new Error('gone'))
  await expect(withSpots(source, [spot(0.1)])).rejects.toThrow('gone')
  await expect(withSpots(source, [spot(0.1)])).resolves.toBeInstanceOf(HTMLCanvasElement)
})
