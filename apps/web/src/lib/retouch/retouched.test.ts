import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'

import type { Drawing } from './module'
import { requestSpots } from './requests'
import { drawSpots, withSpots } from './retouched'

vi.mock('./requests')

const spot = (x: number): RetouchSpot => ({ radius: 0.01, pieces: [{ points: [[x, 0.3]], from: [0.1, 0] }] })
const size = { width: 40, height: 30 }

const putImageData = vi.fn()
const getImageData = vi.fn((_left: number, _top: number, width: number, height: number) => new ImageData(width, height))
beforeEach(() => {
  putImageData.mockReset()
  getImageData.mockClear()
  vi.mocked(requestSpots).mockReset().mockResolvedValue([])
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => ({ putImageData, getImageData, drawImage: () => {} }) as never,
  )
})
afterEach(() => vi.restoreAllMocks())

const picture = () => Object.assign(document.createElement('canvas'), size)

it('takes the photo from the canvas as far as that has it, and draws at the place in it', async () => {
  const [inside, beyond] = [
    { left: 12, top: 11, width: 4, height: 3 },
    { left: 8, top: 11, width: 4, height: 3 },
  ]
  const drawing: Drawing = { spots: [spot(0.4)], size, within: { left: 10, top: 10, width: 20, height: 10 } }
  vi.mocked(requestSpots).mockImplementation(async (_, read) => [read(inside), read(beyond)])
  const readBeyond = vi.fn(() => new ImageData(4, 3))
  const context = picture().getContext('2d')
  if (!context) throw new Error('no context')
  await drawSpots(context, drawing, readBeyond)
  expect(getImageData).toHaveBeenCalledExactlyOnceWith(2, 1, 4, 3)
  expect(readBeyond).toHaveBeenCalledExactlyOnceWith(beyond)
  expect(putImageData.mock.calls.map(([, left, top]) => [left, top])).toEqual([
    [2, 1],
    [-2, 1],
  ])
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
  expect(requestSpots).toHaveBeenCalledTimes(2)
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
