import type { CopyProgress, UncopiedAsset } from '@/lib/api/schema.gen'

/** What copies lack of what they were ordered for. */
export interface Missing {
  /** Those the user still sees. */
  there: readonly UncopiedAsset[]
  /** How many others there are, which are not named: the user may no longer be allowed to see them. */
  gone: number
}

export function missingOf({ failed, stillThere = [] }: CopyProgress): Missing {
  return { there: stillThere, gone: failed.length - stillThere.length }
}

interface Shown {
  missing: Missing
  open: boolean
}

let shown: Shown = { missing: { there: [], gone: 0 }, open: false }
const listeners = new Set<() => void>()

function set(next: Shown) {
  shown = next
  for (const listener of listeners) listener()
}

export const shownMissing = () => shown
export function subscribeMissing(listener: () => void) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** Lists `missing` in a dialog, which outlasts the message it was opened from. */
export const showMissing = (missing: Missing) => set({ missing, open: true })
/** Closes the dialog, whose content stays until it has faded out. */
export const closeMissing = () => set({ ...shown, open: false })
