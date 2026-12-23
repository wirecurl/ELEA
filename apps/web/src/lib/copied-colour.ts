import { useSyncExternalStore } from 'react'

import type { Adjustments } from '@/lib/api/schema.gen'

let copied: Adjustments | undefined
const listeners = new Set<() => void>()

/** Keeps the light and colour of a photo for others, until the page is left. */
export function copyColour(adjustments: Adjustments | undefined): void {
  copied = adjustments
  for (const listener of listeners) listener()
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export const useCopiedColour = () => useSyncExternalStore(subscribe, () => copied)
