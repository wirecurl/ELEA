import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import type { RedEye, RetouchSpot } from '@/lib/api/schema.gen'

import { countAsWide, spaceOf } from '@/lib/color/source-space'

import { requestChanges, requestDarkened, requestSpots } from './requests'
import { COLOURS, drawRetouch, type Ground, lightUnder, spottedAs, withRetouch } from './retouched'

vi.mock('./requests')

const spot = (x: number): RetouchSpot => ({ radius: 0.01, pieces: [{ points: [[x, 0.3]], from: [0.1, 0] }] })
const eye = (x: number): RedEye => ({ at: [x, 0.3], radius: 0.05, least: 2 })
const size = { width: 40, height: 30 }
const picture = () => Object.assign(document.createElement('canvas'), size)

const putImageData = vi.fn()
const drawImage = vi.fn()
const getImageData = vi.fn(
  (_left: number, _top: number, width: number, height: number, _settings?: ImageDataSettings) =>
    new ImageData(width, height),
)
beforeEach(() => {
  putImageData.mockReset()
  drawImage.mockReset()
  vi.mocked(requestChanges).mockReset().mockResolvedValue([])
  getImageData.mockClear()
  vi.mocked(requestSpots).mockReset().mockResolvedValue([])
  vi.mocked(requestDarkened)
    .mockReset()
    .mockImplementation(async (_eyes, _size, parts) => [...parts])
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => ({ putImageData, getImageData, drawImage }) as never,
  )
})
afterEach(() => vi.restoreAllMocks())

const WITHIN = { left: 10, top: 10, width: 20, height: 10 }
const ground = (readBeyond: Ground['readBeyond'] = vi.fn()): Ground => ({
  size,
  within: WITHIN,
  space: 'srgb',
  settings: COLOURS,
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
  await drawRetouch(ground(readBeyond), { retouch: [spot(0.4)] })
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
  const [bare, last] = [ground(), { spots: [spot(0.4)], healed: picture() }]
  await drawRetouch(bare, { retouch: [spot(0.3)] }, last)
  expect(requestChanges).toHaveBeenCalledExactlyOnceWith(size, last.spots, [spot(0.3)])
  const within = { left: 10, top: 12, width: 4, height: 4 }
  expect(vi.mocked(requestSpots).mock.calls.map(([drawing]) => drawing)).toEqual([{ spots: [spot(0.3)], size, within }])
  expect(drawImage.mock.calls).toEqual([
    [last.healed, 0, 0, 20, 10],
    [bare.picture, 0, 2, 4, 4, 0, 2, 4, 4],
  ])
  expect(putImageData.mock.calls.map(([, left, top]) => [left, top])).toEqual([[1, 3]])
})

it('leaves a photo in its space', async () => {
  const photos = [picture(), countAsWide(picture())]
  const drawn = await Promise.all(photos.map((source) => withRetouch(source, { retouch: [spot(0.4)] })))
  expect(drawn.map(spaceOf)).toEqual(['srgb', 'display-p3'])
})

it('leaves a photo without spots as it is', async () => {
  const source = picture()
  await expect(withRetouch(source, { retouch: [] })).resolves.toBe(source)
  await expect(withRetouch(source, {})).resolves.toBe(source)
  expect(requestSpots).not.toHaveBeenCalled()
})

it('draws the same spots of a photo once, and makes another picture for others', async () => {
  const source = picture()
  const first = await withRetouch(source, { retouch: [spot(0.1)] })
  expect(first).not.toBe(source)
  expect(await withRetouch(source, { retouch: [spot(0.2)] })).not.toBe(first)
  expect(await withRetouch(source, { retouch: [spot(0.1)] })).toBe(first)
  expect(requestChanges).toHaveBeenCalledExactlyOnceWith(size, [spot(0.1)], [spot(0.2)])
  // Of many only the last ones are kept.
  for (const x of [0.3, 0.4, 0.5, 0.6]) await withRetouch(source, { retouch: [spot(x)] })
  expect(await withRetouch(source, { retouch: [spot(0.1)] })).not.toBe(first)
})

it('tries again what failed', async () => {
  const source = picture()
  vi.mocked(requestSpots).mockRejectedValueOnce(new Error('gone'))
  await expect(withRetouch(source, { retouch: [spot(0.1)] })).rejects.toThrow('gone')
  await expect(withRetouch(source, { retouch: [spot(0.1)] })).resolves.toBeInstanceOf(HTMLCanvasElement)
})

it('darkens eyes in what the spots left, in the numbers the server has', async () => {
  const bare: Ground = { ...ground(), space: 'display-p3' }
  // The first reaches over the edge of what is drawn, the last is not in it.
  const eyes = [eye(0.26), eye(0.5), eye(0.9)]
  const last = { spots: [], healed: bare.picture }
  const { healed, picture: drawn } = await drawRetouch(bare, { eyes }, last)
  expect(requestSpots).not.toHaveBeenCalled()
  expect(healed).toBe(bare.picture)
  expect(drawn).not.toBe(healed)
  expect(drawImage.mock.calls).toEqual([[healed, 0, 0, 20, 10]])
  const settings = { colorSpace: 'display-p3' }
  expect(getImageData.mock.calls).toEqual([
    [0, 0, 3, 4, settings],
    [8, 0, 4, 4, settings],
  ])
  const [told, of, parts] = vi.mocked(requestDarkened).mock.calls[0]
  expect([told, of]).toEqual([eyes, size])
  expect(parts.map(({ area }) => area)).toEqual([
    { left: 10, top: 10, width: 3, height: 4 },
    { left: 18, top: 10, width: 4, height: 4 },
  ])
  expect(putImageData.mock.calls.map(([, left, top]) => [left, top])).toEqual([
    [0, 0],
    [8, 0],
  ])
})

it('draws the spots no more when only an eye changes, and nothing where there is none', async () => {
  const source = picture()
  const spots = [spot(0.4)]
  const first = await withRetouch(source, { retouch: spots })
  const second = await withRetouch(source, { retouch: spots, eyes: [eye(0.5)] })
  expect(second).not.toBe(first)
  expect(await withRetouch(source, { retouch: spots, eyes: [eye(0.5)] })).toBe(second)
  expect(requestSpots).toHaveBeenCalledOnce()
  expect(requestChanges).not.toHaveBeenCalled()
  expect(requestDarkened).toHaveBeenCalledOnce()
  const { healed, picture: drawn } = await drawRetouch(ground(), { retouch: spots, eyes: [eye(0.9)] })
  expect(drawn).toBe(healed)
})

it('gives the light the spots of the photo above it, as the numbers it has, and leaves out the eyes', async () => {
  const light = { picture: picture(), rendering: {} }
  const spots = [spot(0.4)]
  const photo = await withRetouch(picture(), { retouch: spots, eyes: [eye(0.5)] })
  vi.mocked(requestSpots).mockClear()
  vi.mocked(requestDarkened).mockClear()
  const { getContext } = HTMLCanvasElement.prototype
  vi.mocked(getContext).mockClear()

  const under = await lightUnder(photo, light)
  expect(under?.picture).not.toBe(light.picture)
  expect(under?.rendering).toBe(light.rendering)
  expect(vi.mocked(requestSpots).mock.calls.map(([drawing]) => drawing.spots)).toEqual([spots])
  expect(requestDarkened).not.toHaveBeenCalled()
  const spaces = vi.mocked(getContext).mock.calls.map(([, settings]) => settings)
  expect(spaces.length).toBeGreaterThan(0)
  for (const settings of spaces) expect(settings).toMatchObject({ colorSpace: 'srgb' })

  // For what was made of the photo it is the same picture, which need not go to the graphics card again.
  expect((await lightUnder(spottedAs(picture(), photo), light))?.picture).toBe(under?.picture)
})

it('leaves the light as it is under a photo without spots', async () => {
  const light = { picture: picture(), rendering: {} }
  const photos = [picture(), await withRetouch(picture(), { eyes: [eye(0.5)] })]
  for (const photo of photos) expect(await lightUnder(photo, light)).toBe(light)
  expect(requestSpots).not.toHaveBeenCalled()
})

it('has no light rather than one that shows what a spot covers, and tries again', async () => {
  const light = { picture: picture(), rendering: {} }
  const photo = await withRetouch(picture(), { retouch: [spot(0.4)] })
  vi.mocked(requestSpots).mockRejectedValueOnce(new Error('gone'))
  expect(await lightUnder(photo, light)).toBeUndefined()
  expect(await lightUnder(photo, light)).toBeDefined()
})
