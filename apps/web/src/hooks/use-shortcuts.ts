import { createContext, useContext, useEffect } from 'react'

/** Shortcuts that belong together; keys are named as in `aria-keyshortcuts`. */
export interface ShortcutSection {
  title: string
  items: readonly { keys: readonly string[]; label: string }[]
}

/** The shortcuts of a part of a page, in the language of the moment. The same function stands for the same part. */
export type ShortcutsOf = () => readonly ShortcutSection[]

export const ShortcutsContext = createContext<{
  add: (place: ShortcutsOf) => () => void
  /** Opens the overview. */
  show: () => void
}>({ add: () => () => undefined, show: () => undefined })

/** Lists the shortcuts of a part of the page in its overview while that part is there. */
export function useShortcutsOf(place: ShortcutsOf) {
  const { add } = useContext(ShortcutsContext)
  useEffect(() => add(place), [add, place])
}

/** Opens the overview of the page. */
export const useShortcutsDialog = () => useContext(ShortcutsContext).show
