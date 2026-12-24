import { type ReactNode, useCallback, useLayoutEffect, useMemo, useState, useSyncExternalStore } from 'react'

import { ThemeContext } from '@/hooks/use-theme'
import {
  applyTheme,
  loadTheme,
  resolveTheme,
  saveTheme,
  subscribeToSystemTheme,
  systemPrefersDark,
  type Theme,
} from '@/lib/theme'

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [theme, setThemeState] = useState(loadTheme)
  const systemDark = useSyncExternalStore(subscribeToSystemTheme, systemPrefersDark)
  const resolved = resolveTheme(theme, systemDark)

  useLayoutEffect(() => applyTheme(resolved), [resolved])

  const setTheme = useCallback((next: Theme) => {
    saveTheme(next)
    setThemeState(next)
  }, [])

  const value = useMemo(() => ({ theme, resolved, setTheme }), [theme, resolved, setTheme])
  return <ThemeContext value={value}>{children}</ThemeContext>
}
