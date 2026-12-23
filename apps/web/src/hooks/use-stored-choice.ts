import { useCallback, useSyncExternalStore } from 'react'

const listeners = new Set<() => void>()
/** What was chosen while the storage is unavailable, for as long as the page is open. */
const unsaved = new Map<string, string>()

function subscribe(onChange: () => void) {
  listeners.add(onChange)
  // Fires for changes in other tabs only.
  window.addEventListener('storage', onChange)
  return () => {
    listeners.delete(onChange)
    window.removeEventListener('storage', onChange)
  }
}

function load(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return unsaved.get(key) ?? null
  }
}

function save(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key)
    else localStorage.setItem(key, value)
  } catch {
    if (value === null) unsaved.delete(key)
    else unsaved.set(key, value)
  }
  for (const listener of listeners) listener()
}

/** One of `values` that this browser remembers under `key`, the first of them until another is chosen. */
export function useStoredChoice<T extends string>(
  key: string,
  values: readonly [T, ...T[]],
): readonly [T, (value: T) => void] {
  const saved = useSyncExternalStore(subscribe, () => load(key))
  const [standard] = values
  const choose = useCallback((value: T) => save(key, value === standard ? null : value), [key, standard])
  return [values.find((value) => value === saved) ?? standard, choose]
}
