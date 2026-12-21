import { describe, expect, it } from 'vitest'

import { safeRedirect } from './redirect'

describe('safeRedirect', () => {
  it('keeps a path on this origin with its search and hash', () => {
    expect(safeRedirect('/albums')).toBe('/albums')
    expect(safeRedirect('/albums?sort=name#top')).toBe('/albums?sort=name#top')
    expect(safeRedirect(`${window.location.origin}/trash`)).toBe('/trash')
  })

  it('drops anything that leaves this origin', () => {
    for (const value of [
      'https://evil.example/',
      '//evil.example/path',
      '/\\evil.example',
      '/\t/evil.example',
      'javascript:alert(1)',
      'data:text/html,hi',
    ]) {
      expect(safeRedirect(value), value).toBeUndefined()
    }
  })

  it('drops what is not a non-empty string', () => {
    for (const value of [undefined, null, '', 42, ['/albums'], { to: '/' }]) {
      expect(safeRedirect(value)).toBeUndefined()
    }
  })
})
