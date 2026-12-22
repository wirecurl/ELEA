import { afterEach, describe, expect, it, vi } from 'vitest'

import { loadAlbumsShown, saveAlbumsShown } from './sidebar-albums'

afterEach(() => {
  localStorage.clear()
  vi.restoreAllMocks()
})

describe('the albums in the sidebar', () => {
  it('are shown until folded away, and stay as the user left them', () => {
    expect(loadAlbumsShown()).toBe(true)
    saveAlbumsShown(false)
    expect(loadAlbumsShown()).toBe(false)
    saveAlbumsShown(true)
    expect(loadAlbumsShown()).toBe(true)
    expect(localStorage.length).toBe(0)
  })

  it('are shown when storage is unavailable or holds something else', () => {
    localStorage.setItem('elea-sidebar-albums', 'folded')
    expect(loadAlbumsShown()).toBe(true)
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new DOMException('blocked', 'SecurityError')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('blocked', 'SecurityError')
    })
    expect(loadAlbumsShown()).toBe(true)
    expect(() => saveAlbumsShown(false)).not.toThrow()
  })
})
