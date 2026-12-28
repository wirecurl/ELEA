import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

beforeEach(() => void vi.resetModules())
afterEach(() => void vi.restoreAllMocks())

describe('whether the browser reads HEIC', () => {
  it.each([
    ['one that does', () => Promise.resolve(), 64, true],
    ['one that does not', () => Promise.reject(new Error('unknown format')), 0, false],
    ['one that says so but shows nothing', () => Promise.resolve(), 0, false],
  ])('asks %s once, with a photo of its own', async (_, decode, width, expected) => {
    const tried = vi.spyOn(HTMLImageElement.prototype, 'decode').mockImplementation(decode)
    vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(width)
    const { readsHeic } = await import('./heic')

    expect(await Promise.all([readsHeic(), readsHeic()])).toEqual([expected, expected])
    expect(await readsHeic()).toBe(expected)
    expect(tried).toHaveBeenCalledTimes(1)
    expect((tried.mock.contexts[0] as HTMLImageElement).src).toMatch(/^data:image\/heic;base64,/)
  })
})
