import { describe, expect, it } from 'vitest'

import { DecodeError } from './client'
import { decodeInvitation, decodeMe, decodeServerInfo } from './types'

const me = {
  id: '01890a5d-ac96-774b-bcce-b302099a8057',
  username: 'anna',
  name: 'Anna',
  isAdmin: true,
  personalLibraryId: '01890a5d-ac96-774b-bcce-b302099a8058',
}

describe('decoders', () => {
  it('accept a valid body and drop unknown fields', () => {
    expect(decodeMe({ ...me, extra: 1 })).toEqual(me)
    expect(decodeServerInfo({ version: '0.1.0', needsSetup: false })).toEqual({ version: '0.1.0', needsSetup: false })
    expect(decodeInvitation({ admin: false })).toEqual({ admin: false })
  })

  it('reject a missing field', () => {
    const { isAdmin: _, ...withoutAdmin } = me
    expect(() => decodeMe(withoutAdmin)).toThrow(DecodeError)
  })

  it('reject a field of the wrong type', () => {
    expect(() => decodeServerInfo({ version: '0.1.0', needsSetup: 'false' })).toThrow(DecodeError)
    expect(() => decodeMe({ ...me, id: 7 })).toThrow(DecodeError)
  })

  it('reject anything but an object', () => {
    for (const value of [null, undefined, [], 'x', 1, true]) {
      expect(() => decodeInvitation(value)).toThrow(DecodeError)
    }
  })
})
