import { act, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useTheme } from '@/hooks/use-theme'
import { THEME_STORAGE_KEY } from '@/lib/theme'

import { ThemeProvider } from './theme-provider'

let systemDark = false
const listeners = new Set<() => void>()

function setSystemDark(dark: boolean) {
  systemDark = dark
  for (const listener of listeners) listener()
}

function Probe() {
  const { theme, setTheme } = useTheme()
  return (
    <>
      <output>{theme}</output>
      <button type="button" onClick={() => setTheme('dark')}>
        dark
      </button>
      <button type="button" onClick={() => setTheme('system')}>
        system
      </button>
    </>
  )
}

const isDark = () => document.documentElement.classList.contains('dark')

beforeEach(() => {
  localStorage.clear()
  document.documentElement.className = ''
  systemDark = false
  listeners.clear()
  vi.stubGlobal('matchMedia', () => ({
    get matches() {
      return systemDark
    },
    addEventListener: (_: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) => listeners.delete(listener),
  }))
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('ThemeProvider', () => {
  it('starts from the saved choice', () => {
    localStorage.setItem(THEME_STORAGE_KEY, 'dark')
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    expect(screen.getByRole('status').textContent).toBe('dark')
    expect(isDark()).toBe(true)
  })

  it('applies and saves a new choice', () => {
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    act(() => screen.getByRole('button', { name: 'dark' }).click())
    expect(isDark()).toBe(true)
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
  })

  it('follows the system while set to system', () => {
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    expect(isDark()).toBe(false)
    act(() => setSystemDark(true))
    expect(isDark()).toBe(true)
  })

  it('ignores the system once a choice is made', () => {
    systemDark = true
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    act(() => screen.getByRole('button', { name: 'dark' }).click())
    act(() => setSystemDark(false))
    expect(isDark()).toBe(true)
    act(() => screen.getByRole('button', { name: 'system' }).click())
    expect(isDark()).toBe(false)
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()
  })
})
