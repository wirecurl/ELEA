import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import indexHtml from '../../index.html?raw'
import { applyTheme, loadTheme, resolveTheme, saveTheme, THEME_STORAGE_KEY } from './theme'

function stubSystemDark(dark: boolean) {
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: dark && query === '(prefers-color-scheme: dark)',
    addEventListener: () => {},
    removeEventListener: () => {},
  }))
}

function breakStorage() {
  const fail = () => {
    throw new DOMException('blocked', 'SecurityError')
  }
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(fail)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(fail)
  vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(fail)
}

beforeEach(() => {
  localStorage.clear()
  document.documentElement.className = ''
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('theme storage', () => {
  it('defaults to the system theme', () => {
    expect(loadTheme()).toBe('system')
  })

  it('round-trips a choice', () => {
    saveTheme('dark')
    expect(loadTheme()).toBe('dark')
    saveTheme('light')
    expect(loadTheme()).toBe('light')
  })

  it('removes the entry when going back to the system theme', () => {
    saveTheme('dark')
    saveTheme('system')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()
  })

  it('ignores a value it does not know', () => {
    localStorage.setItem(THEME_STORAGE_KEY, 'sepia')
    expect(loadTheme()).toBe('system')
  })

  it('falls back to the system theme when storage throws', () => {
    breakStorage()
    expect(loadTheme()).toBe('system')
    expect(() => saveTheme('dark')).not.toThrow()
    expect(() => saveTheme('system')).not.toThrow()
  })
})

describe('resolveTheme', () => {
  it('follows the system only for the system choice', () => {
    expect(resolveTheme('system', true)).toBe('dark')
    expect(resolveTheme('system', false)).toBe('light')
    expect(resolveTheme('light', true)).toBe('light')
    expect(resolveTheme('dark', false)).toBe('dark')
  })
})

describe('applyTheme', () => {
  it('toggles the dark class on the root', () => {
    applyTheme('dark')
    expect(document.documentElement.classList.contains('dark')).toBe(true)
    applyTheme('light')
    expect(document.documentElement.classList.contains('dark')).toBe(false)
  })
})

describe('the script in index.html', () => {
  const script = new DOMParser().parseFromString(indexHtml, 'text/html').querySelector('head script:not([src])')
  const run = () => new Function(script?.textContent ?? '')()
  const isDark = () => document.documentElement.classList.contains('dark')

  it('exists', () => {
    expect(script).not.toBeNull()
  })

  it('reads the key the app writes', () => {
    stubSystemDark(false)
    saveTheme('dark')
    run()
    expect(isDark()).toBe(true)
  })

  it('keeps light when the system is dark', () => {
    stubSystemDark(true)
    saveTheme('light')
    run()
    expect(isDark()).toBe(false)
  })

  it('follows the system without a choice', () => {
    stubSystemDark(true)
    run()
    expect(isDark()).toBe(true)
  })

  it('follows the system for an unknown value', () => {
    stubSystemDark(false)
    localStorage.setItem(THEME_STORAGE_KEY, 'sepia')
    document.documentElement.classList.add('dark')
    run()
    expect(isDark()).toBe(false)
  })

  it('follows the system when storage throws', () => {
    stubSystemDark(true)
    breakStorage()
    run()
    expect(isDark()).toBe(true)
  })
})
