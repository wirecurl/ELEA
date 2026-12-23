import { describe, expect, it } from 'vitest'

import { GUEST_FILES, mayBeSent } from './files'

const file = (name: string, type = '') => new File(['x'], name, { type })

describe('mayBeSent', () => {
  it('goes by the type or the extension, whichever the browser knows', () => {
    expect(mayBeSent(file('IMG_1.HEIC'))).toBe(true)
    expect(mayBeSent(file('image', 'image/JPEG'))).toBe(true)
    expect(mayBeSent(file('clip.mov', 'application/octet-stream'))).toBe(true)
  })

  it('refuses what the server refuses', () => {
    expect(mayBeSent(file('letter.pdf', 'application/pdf'))).toBe(false)
    expect(mayBeSent(file('drawing.svg', 'image/svg+xml'))).toBe(false)
    expect(mayBeSent(file('DSC1.dng', 'image/x-adobe-dng'))).toBe(false)
    expect(mayBeSent(file('jpg'))).toBe(true)
    expect(mayBeSent(file(''))).toBe(false)
  })

  it('names HEIC in the picker, without which an iPhone converts it', () => {
    expect(GUEST_FILES.split(',')).toEqual(expect.arrayContaining(['image/heic', '.heic', 'video/quicktime', '.mov']))
  })
})
