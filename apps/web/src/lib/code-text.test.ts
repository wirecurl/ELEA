import { describe, expect, it } from 'vitest'

// The apps go by the same cases.
import cases from '../../../../crates/code-text/cases.json'
import { addressIn, visiblePieces } from './code-text'

describe('addressIn', () => {
  it.each(cases.addresses)('tells the host in $text', ({ text, before, host, after, foreign = false }) =>
    expect(addressIn(text)).toEqual({ href: before + host + after, before, host, after, foreign }),
  )

  it.each(cases.others)('does not lead to %j', (text) => expect(addressIn(text)).toBeUndefined())

  it('takes no address nobody can check', () => {
    const start = 'https://example.org/'
    const of = (length: number) => start + 'a'.repeat(length - start.length)
    expect(addressIn(of(2048))).toBeDefined()
    expect(addressIn(of(2049))).toBeUndefined()
    expect(addressIn(start + '🎉'.repeat(1015))).toBeUndefined()
  })
})

describe('visiblePieces', () => {
  it.each(cases.texts)('shows what would not show in $text', ({ text, pieces }) =>
    expect(visiblePieces(text)).toEqual(pieces.map(({ text, hidden = false }) => ({ text, hidden }))),
  )
})
