import { beforeEach, expect, it, vi } from 'vitest'

import { partOf } from '@/lib/color/painter'

import { findInFile, findInPreview } from './eye-search'
import { requestEye } from './requests'

vi.mock('./requests')
vi.mock('@/lib/color/painter', async (original) => ({ ...(await original<object>()), partOf: vi.fn() }))

const picture = (width: number, height: number) => Object.assign(document.createElement('canvas'), { width, height })
const place = { at: [0.4, 0.3], reach: 0.01 }
const eyeOf = (radius: number) => ({ at: [0.4, 0.3], radius, least: 2 })
const area = { left: 10, top: 20, width: 2, height: 1 }

beforeEach(() => {
  vi.mocked(partOf)
    .mockReset()
    .mockImplementation(() => new ImageData(2, 1))
  vi.mocked(requestEye).mockReset().mockResolvedValue(undefined)
})

it('reads the photo in the numbers the server has of it', async () => {
  vi.mocked(requestEye).mockImplementation(async (_, read) => {
    expect(read(area)).toEqual({ area, data: new Uint8ClampedArray(8) })
    return eyeOf(0.01)
  })
  const preview = picture(2000, 1500)
  await expect(findInPreview(preview, place, 'display-p3')).resolves.toEqual({ eye: eyeOf(0.01), sure: true })
  expect(partOf).toHaveBeenCalledExactlyOnceWith(preview, area, 'display-p3')
  vi.mocked(partOf).mockReturnValue(undefined)
  await expect(findInPreview(preview, place, 'srgb')).rejects.toThrow()
})

it.each([
  ['a pupil 8 pixels wide', 0.004, true],
  ['a smaller one', 0.003, false],
])('is sure of %s, or not', async (_, radius, sure) => {
  vi.mocked(requestEye).mockResolvedValue(eyeOf(radius))
  const found = await findInPreview(picture(1500, 2000), place, 'srgb')
  expect(found).toEqual({ eye: eyeOf(radius), sure })
})

it('is never sure that there is none', async () => {
  const found = findInPreview(picture(2000, 1500), place, 'srgb')
  await expect(found).resolves.toEqual({ eye: undefined, sure: false })
})

it('looks only for small ones in the file', async () => {
  const file = new Image()
  vi.spyOn(file, 'naturalWidth', 'get').mockReturnValue(6000)
  vi.spyOn(file, 'naturalHeight', 'get').mockReturnValue(4500)
  vi.mocked(requestEye).mockResolvedValue(eyeOf(0.002))
  await expect(findInFile(file, place, picture(2000, 1500), 'srgb')).resolves.toEqual(eyeOf(0.002))
  const aim = { ...place, size: { width: 6000, height: 4500 }, most: 0.004 }
  expect(requestEye).toHaveBeenCalledExactlyOnceWith(aim, expect.anything())
})
