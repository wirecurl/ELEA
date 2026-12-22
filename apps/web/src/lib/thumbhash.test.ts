import { rgbaToThumbHash } from 'thumbhash'
import { describe, expect, it } from 'vitest'

import { thumbhashUrl } from './thumbhash'

const red = () => {
  const rgba = new Uint8Array(8 * 8 * 4)
  for (let index = 0; index < rgba.length; index += 4) rgba.set([200, 30, 30, 255], index)
  return btoa(String.fromCharCode(...rgbaToThumbHash(8, 8, rgba)))
}

describe('thumbhashUrl', () => {
  it('decodes a thumbhash into an image and returns the same one again', () => {
    const hash = red()

    const url = thumbhashUrl(hash)

    expect(url).toMatch(/^data:image\/png;base64,/)
    expect(thumbhashUrl(hash)).toBe(url)
  })

  it('gives nothing for a hash that is not base64 or too short', () => {
    expect(thumbhashUrl('not base64!')).toBeUndefined()
    expect(thumbhashUrl('')).toBeUndefined()
  })
})
