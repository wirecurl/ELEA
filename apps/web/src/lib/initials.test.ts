import { describe, expect, it } from 'vitest'

import { initials } from './initials'

describe('initials', () => {
  it('takes the first and last word', () => {
    expect(initials('Anna Berg')).toBe('AB')
    expect(initials('anna maria berg')).toBe('AB')
    expect(initials('  Anna  ')).toBe('A')
  })

  it('keeps letters outside the basic plane whole', () => {
    expect(initials('𝒜nna Øster')).toBe('𝒜Ø')
  })

  it('is empty for an empty name', () => {
    expect(initials('   ')).toBe('')
  })
})
