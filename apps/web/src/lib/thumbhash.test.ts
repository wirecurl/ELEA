import { rgbaToThumbHash } from 'thumbhash'
import { describe, expect, it, vi } from 'vitest'

import { cachedThumbhashUrl, decodeThumbhashes, thumbhashColour, thumbhashUrl } from './thumbhash'

const solid = (r: number, g: number, b: number) => {
  const rgba = new Uint8Array(8 * 8 * 4)
  for (let index = 0; index < rgba.length; index += 4) rgba.set([r, g, b, 255], index)
  return btoa(String.fromCharCode(...rgbaToThumbHash(8, 8, rgba)))
}

describe('thumbhashUrl', () => {
  it('decodes a thumbhash into an image and returns the same one again', () => {
    const hash = solid(200, 30, 30)

    const url = thumbhashUrl(hash)

    expect(url).toMatch(/^data:image\/png;base64,/)
    expect(thumbhashUrl(hash)).toBe(url)
  })

  it('gives nothing for a hash that is not base64 or too short', () => {
    expect(thumbhashUrl('not base64!')).toBeUndefined()
    expect(thumbhashUrl('')).toBeUndefined()
  })
})

describe('decodeThumbhashes', () => {
  it('decodes placeholders off the main thread and keeps them for tiles to take without decoding', async () => {
    const hashes = [solid(10, 200, 30), solid(10, 30, 200)]
    expect(cachedThumbhashUrl(hashes[0] ?? '')).toBeUndefined()

    await decodeThumbhashes([...hashes, ...hashes])

    for (const hash of hashes) expect(cachedThumbhashUrl(hash)).toMatch(/^blob:/)
    expect(cachedThumbhashUrl(hashes[0] ?? '')).toBe(thumbhashUrl(hashes[0] ?? ''))
  })

  it('revokes the blob URLs of placeholders it forgets', async () => {
    const revoke = vi.spyOn(URL, 'revokeObjectURL')
    const hashes = Array.from({ length: 3001 }, (_, index) => solid(index % 256, Math.floor(index / 256) * 16, 77))
    const unique = [...new Set(hashes)]

    await decodeThumbhashes(unique)

    expect(unique.length).toBeGreaterThan(3000)
    expect(revoke).toHaveBeenCalled()
    for (const [url] of revoke.mock.calls) expect(url).toMatch(/^blob:/)
  })

  it('answers at once when everything is decoded already', async () => {
    const hash = solid(90, 90, 90)
    thumbhashUrl(hash)
    const worker = vi.fn()
    vi.stubGlobal('Worker', worker)

    await decodeThumbhashes([hash])

    expect(worker).not.toHaveBeenCalled()
  })
})

describe('thumbhashColour', () => {
  it('gives the average colour of a thumbhash, or nothing for a broken one', () => {
    expect(thumbhashColour(solid(200, 30, 30))).toMatch(/^rgb\((19\d|20\d) (2\d|3\d) (2\d|3\d)\)$/)
    expect(thumbhashColour('AAA')).toBeUndefined()
  })
})
