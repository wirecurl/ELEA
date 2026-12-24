import { createContext, useContext } from 'react'

import type { ResolvedTheme, Theme } from '@/lib/theme'

export interface ThemeContextValue {
  theme: Theme
  /** What `system` comes to. */
  resolved: ResolvedTheme
  setTheme: (theme: Theme) => void
}

export const ThemeContext = createContext<ThemeContextValue | null>(null)

export function useTheme(): ThemeContextValue {
  const context = useContext(ThemeContext)
  if (!context) throw new Error('useTheme must be used within a ThemeProvider')
  return context
}
