import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import { spaceOf } from '@/lib/color/source-space'

/** What a canvas gives back of the red of Display P3, and in which space. */
let red: { data: number[]; colorSpace?: string } | undefined

beforeEach(() => {
  // What the browser can do is found out once.
  vi.resetModules()
  red = { data: [255, 0, 0, 255], colorSpace: 'display-p3' }
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => (red ? { fillRect: () => {}, getImageData: () => red, drawImage: () => {} } : null) as never,
  )
})
afterEach(() => vi.restoreAllMocks())

const holds = async () => (await import('./wide-preview')).holdsWide()

it('counts on canvases that give the red of Display P3 back', async () => {
  await expect(holds()).resolves.toBe(true)
})

it.each([
  ['have only sRGB', { data: [255, 0, 0, 255], colorSpace: 'srgb' }],
  ['do not tell what they have', { data: [255, 0, 0, 255] }],
  ['do not know the colour', { data: [0, 0, 0, 255], colorSpace: 'display-p3' }],
  ['are not to be had', undefined],
])('does not count on canvases that %s', async (_, given) => {
  red = given
  await expect(holds()).resolves.toBe(false)
})

it('draws the preview into a canvas that counts as wide', async () => {
  vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
  vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(20)
  vi.spyOn(HTMLImageElement.prototype, 'naturalHeight', 'get').mockReturnValue(10)
  const { loadWidePreview } = await import('./wide-preview')
  // The same module as the one that was loaded just now has it.
  const { spaceOf: spaceNow } = await import('@/lib/color/source-space')
  const canvas = await loadWidePreview('/wide')
  expect(canvas && [canvas.width, canvas.height, spaceNow(canvas)]).toEqual([20, 10, 'display-p3'])
  expect(canvas && spaceOf(canvas)).toBe('srgb')
})

it('has none when it cannot be loaded or nobody waits for it any more', async () => {
  const { loadWidePreview } = await import('./wide-preview')
  const decode = vi.spyOn(HTMLImageElement.prototype, 'decode').mockRejectedValueOnce(new Error('gone'))
  await expect(loadWidePreview('/wide')).resolves.toBeUndefined()
  decode.mockResolvedValue(undefined)
  const ending = new AbortController()
  const loading = loadWidePreview('/wide', ending.signal)
  ending.abort()
  await expect(loading).resolves.toBeUndefined()
})
