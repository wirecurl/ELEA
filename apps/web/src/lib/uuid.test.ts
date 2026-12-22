import { describe, expect, it } from 'vitest'

import { uuidv7 } from './uuid'

describe('uuidv7', () => {
  it('starts with the time in milliseconds and carries version and variant', () => {
    const id = uuidv7(0x0189_0a5d_ac96)

    expect(id).toMatch(/^01890a5d-ac96-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)
  })

  it('differs each time within the same millisecond', () => {
    expect(uuidv7(1)).not.toEqual(uuidv7(1))
  })

  it('sorts by time', () => {
    expect(uuidv7(1) < uuidv7(2)).toBe(true)
    expect(uuidv7(2 ** 40 - 1) < uuidv7(2 ** 40)).toBe(true)
  })
})
