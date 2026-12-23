import { act, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { useStoredChoice } from './use-stored-choice'

const KEY = 'elea-test-choice'
const useSize = () => useStoredChoice(KEY, ['small', 'large'])

afterEach(() => {
  localStorage.clear()
  vi.restoreAllMocks()
})

describe('useStoredChoice', () => {
  it('remembers what was chosen everywhere it is used, and stores nothing for the standard', () => {
    const { result } = renderHook(useSize)
    const elsewhere = renderHook(useSize)
    expect(result.current[0]).toBe('small')

    act(() => result.current[1]('large'))
    expect(result.current[0]).toBe('large')
    expect(elsewhere.result.current[0]).toBe('large')
    expect(localStorage.getItem(KEY)).toBe('large')

    act(() => elsewhere.result.current[1]('small'))
    expect(result.current[0]).toBe('small')
    expect(localStorage.getItem(KEY)).toBeNull()
  })

  it('takes the standard for a value it does not know, and follows other tabs', () => {
    localStorage.setItem(KEY, 'huge')
    const { result } = renderHook(useSize)
    expect(result.current[0]).toBe('small')

    act(() => {
      localStorage.setItem(KEY, 'large')
      window.dispatchEvent(new StorageEvent('storage', { key: KEY }))
    })
    expect(result.current[0]).toBe('large')
  })

  it('keeps the choice for the open page when the browser stores nothing', () => {
    const blocked = () => {
      throw new DOMException('blocked', 'SecurityError')
    }
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(blocked)
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(blocked)
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(blocked)
    const { result } = renderHook(useSize)

    act(() => result.current[1]('large'))
    expect(result.current[0]).toBe('large')
    act(() => result.current[1]('small'))
    expect(result.current[0]).toBe('small')
  })
})
