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
  vi.mocked(requestEye).mockReset().mockResolvedValue({ sure: false })
})

it('reads the photo in the numbers the server has of it', async () => {
  vi.mocked(requestEye).mockImplementation(async (_, read) => {
    expect(read(area)).toEqual({ area, data: new Uint8ClampedArray(8) })
    return { eye: eyeOf(0.01), sure: true }
  })
  const preview = picture(2000, 1500)
  await expect(findInPreview(preview, place, 'display-p3')).resolves.toEqual({ eye: eyeOf(0.01), sure: true })
  expect(partOf).toHaveBeenCalledExactlyOnceWith(preview, area, 'display-p3')
  vi.mocked(partOf).mockReturnValue(undefined)
  await expect(findInPreview(preview, place, 'srgb')).rejects.toThrow()
})

it('says whether the preview is sure', async () => {
  vi.mocked(requestEye).mockResolvedValue({ eye: eyeOf(0.003), sure: false })
  const found = await findInPreview(picture(1500, 2000), place, 'srgb')
  expect(found).toEqual({ eye: eyeOf(0.003), sure: false })
  const aim = { ...place, size: { width: 1500, height: 2000 } }
  expect(requestEye).toHaveBeenCalledExactlyOnceWith(aim, expect.anything())
})

it('says in the file how large the preview is that was not sure', async () => {
  const file = new Image()
  vi.spyOn(file, 'naturalWidth', 'get').mockReturnValue(6000)
  vi.spyOn(file, 'naturalHeight', 'get').mockReturnValue(4500)
  vi.mocked(requestEye).mockResolvedValue({ eye: eyeOf(0.002), sure: true })
  await expect(findInFile(file, place, picture(2000, 1500), 'srgb')).resolves.toEqual(eyeOf(0.002))
  const aim = { ...place, size: { width: 6000, height: 4500 }, unsure: 2000 }
  expect(requestEye).toHaveBeenCalledExactlyOnceWith(aim, expect.anything())
})
