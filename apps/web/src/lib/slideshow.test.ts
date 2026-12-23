import { afterEach, describe, expect, it, vi } from 'vitest'

import { indexAt, loadSeconds, saveSeconds, type Slide } from './slideshow'

afterEach(() => {
  vi.restoreAllMocks()
  localStorage.clear()
})

describe('the time of a photo', () => {
  it('is five seconds until another one is chosen, and kept in this browser', () => {
    expect(loadSeconds()).toBe(5)
    saveSeconds(10)
    expect(loadSeconds()).toBe(10)
    saveSeconds(5)
    expect(localStorage).toHaveLength(0)
  })

  it('ignores what is no choice', () => {
    for (const saved of ['', '0', '7', 'NaN', '5.0']) {
      localStorage.setItem('elea-slideshow-seconds', saved)
      expect(loadSeconds()).toBe(5)
    }
  })

  it('does without a storage', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('denied')
    })
    expect(loadSeconds()).toBe(5)
    expect(() => saveSeconds(10)).not.toThrow()
  })
})

describe('the place in the slideshow', () => {
  const slides = ['a', 'b', 'c'].map((id): Slide => ({
    id,
    kind: 'image',
    livePhoto: false,
    thumbhash: null,
    capture: null,
    favourite: false,
  }))

  it('follows the asset when others arrive before it', () => {
    expect(indexAt(slides, { id: 'c', index: 0 })).toBe(2)
  })

  it('stays where it was once the asset is gone', () => {
    expect(indexAt(slides, { id: 'x', index: 1 })).toBe(1)
    expect(indexAt(slides, { id: 'x', index: 5 })).toBe(2)
    expect(indexAt(slides, { id: undefined, index: 0 })).toBe(0)
  })

  it('is nowhere without any', () => {
    expect(indexAt([], { id: 'a', index: 0 })).toBe(-1)
  })
})
