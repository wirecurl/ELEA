import { useSyncExternalStore } from 'react'

import type { Adjustments } from '@/lib/api/schema.gen'

import { isAdjustments, tidy } from './adjustments'

export const COPIED_COLOUR_KEY = 'elea-copied-colour'

function parsed(saved: string | null): Adjustments | undefined {
  if (saved === null) return undefined
  try {
    const value: unknown = JSON.parse(saved)
    return isAdjustments(value) ? value : undefined
  } catch {
    return undefined
  }
}

function load(): Adjustments | undefined {
  try {
    return parsed(localStorage.getItem(COPIED_COLOUR_KEY))
  } catch {
    // Storage is unavailable.
    return undefined
  }
}

let copied = load()
const listeners = new Set<() => void>()

function hold(adjustments: Adjustments | undefined) {
  copied = adjustments
  for (const listener of listeners) listener()
}

// Another tab copied, or signed out. The key is missing when all of the storage was cleared.
window.addEventListener('storage', ({ key, newValue }) => {
  if (key === COPIED_COLOUR_KEY || key === null) hold(parsed(newValue))
})

/** Keeps the light and colour of a photo for others, across reloads and tabs. */
export function copyColour(adjustments: Adjustments): void {
  const settings = tidy(adjustments)
  hold(settings)
  try {
    localStorage.setItem(COPIED_COLOUR_KEY, JSON.stringify(settings))
  } catch {
    // Storage is unavailable; it lasts until the page is left.
  }
}

/** Forgets what was copied, when the user signs out. */
export function forgetCopiedColour(): void {
  hold(undefined)
  try {
    localStorage.removeItem(COPIED_COLOUR_KEY)
  } catch {
    // Storage is unavailable, so there is nothing in it.
  }
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export const useCopiedColour = () => useSyncExternalStore(subscribe, () => copied)
