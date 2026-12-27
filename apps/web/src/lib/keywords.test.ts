import { describe, expect, it } from 'vitest'

import { isSameKeyword, keywordOf, keywordOptions, sortedKeywords } from './keywords'

describe('a keyword', () => {
  it('is tidied, and none when it is empty, too long or has control characters', () => {
    expect(keywordOf('  Am   See ')).toBe('Am See')
    expect(keywordOf('Ka\u0308se')).toBe('Käse')
    expect(keywordOf('ü'.repeat(100))).toBe('ü'.repeat(100))
    for (const typed of ['', '   ', 'ü'.repeat(101), 'a\u0007b']) expect(keywordOf(typed)).toBeUndefined()
  })

  it('is the same whatever its case and the form of its letters, but not without its accents', () => {
    expect(isSameKeyword('CAFÉ', 'cafe\u0301')).toBe(true)
    expect(isSameKeyword('Bär', 'Bar')).toBe(false)
  })
})

it('sorts keywords as the server does', () => {
  expect(sortedKeywords(['zoo', 'Ära', 'Berg', 'affe'])).toEqual(['affe', 'Berg', 'zoo', 'Ära'])
})

it('offers each keyword once, spelled as it was chosen, and those nobody uses any more', () => {
  const used = [
    { name: 'Zoo', assetCount: 9 },
    { name: 'See', assetCount: 1 },
  ]
  expect(keywordOptions(used, ['ZOO', 'Alt']).map(({ value }) => value)).toEqual(['ZOO', 'See', 'Alt'])
})
