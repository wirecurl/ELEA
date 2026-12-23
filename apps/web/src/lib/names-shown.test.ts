import { afterEach, describe, expect, it, vi } from 'vitest'

import { loadNamesShown, saveNamesShown } from './names-shown'

afterEach(() => {
  vi.unstubAllGlobals()
  localStorage.clear()
})

describe('names on photos', () => {
  it('are off until asked for, and stay as chosen', () => {
    expect(loadNamesShown()).toBe(false)
    saveNamesShown(true)
    expect(loadNamesShown()).toBe(true)
    saveNamesShown(false)
    expect(loadNamesShown()).toBe(false)
  })

  it('are off without storage', () => {
    const refuse = () => {
      throw new DOMException('denied', 'SecurityError')
    }
    vi.stubGlobal('localStorage', { getItem: refuse, setItem: refuse, removeItem: refuse })
    expect(() => saveNamesShown(true)).not.toThrow()
    expect(() => saveNamesShown(false)).not.toThrow()
    expect(loadNamesShown()).toBe(false)
  })
})
