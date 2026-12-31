import { useSyncExternalStore } from 'react'

import type { Adjustments, EditStyle, PhotoEdit } from '@/lib/api/schema.gen'

import { isAdjustments, isEditStyle, tidy } from './adjustments'
import { RAW_PROCESS } from './base'
import { styleIn, tidyStyle } from './edit-style'

export const COPIED_COLOUR_KEY = 'elea-copied-colour'

export interface CopiedColour {
  adjustments: Adjustments
  /** The style that is in them. */
  style?: EditStyle
  /** That of the edit they are from, which says what their temperatures mean. */
  raw?: PhotoEdit['raw']
}

function parsed(saved: string | null): CopiedColour | undefined {
  if (saved === null) return undefined
  try {
    const value: unknown = JSON.parse(saved)
    if (typeof value !== 'object' || value === null || !('adjustments' in value)) return undefined
    const { adjustments } = value
    const style = 'style' in value ? value.style : undefined
    const raw = 'raw' in value ? value.raw : undefined
    if (!isAdjustments(adjustments) || (style !== undefined && !isEditStyle(style))) return undefined
    if (raw !== undefined && raw !== RAW_PROCESS) return undefined
    return { adjustments, style, raw }
  } catch {
    return undefined
  }
}

function load(): CopiedColour | undefined {
  try {
    return parsed(localStorage.getItem(COPIED_COLOUR_KEY))
  } catch {
    // Storage is unavailable.
    return undefined
  }
}

let copied = load()
const listeners = new Set<() => void>()

function hold(colour: CopiedColour | undefined) {
  copied = colour
  for (const listener of listeners) listener()
}

// Another tab copied, or signed out. The key is missing when all of the storage was cleared.
window.addEventListener('storage', ({ key, newValue }) => {
  if (key === COPIED_COLOUR_KEY || key === null) hold(parsed(newValue))
})

/** Keeps the light and colour of a photo for others, across reloads and tabs. */
export function copyColour(adjustments: Adjustments, style?: EditStyle | null, raw?: PhotoEdit['raw']): void {
  const found = styleIn(adjustments, style)
  const colour = { adjustments: tidy(adjustments), style: found && tidyStyle(found), raw: raw || undefined }
  hold(colour)
  try {
    localStorage.setItem(COPIED_COLOUR_KEY, JSON.stringify(colour))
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
