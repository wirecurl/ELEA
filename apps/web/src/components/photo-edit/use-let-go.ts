import { createContext, useContext, useEffect, useEffectEvent } from 'react'

/** How often the draft became something else than what a drag made of it, as by an undo. */
export const LeapsContext = createContext(0)

/** Has a drag end then: it goes on from what was there when it began, and would bring that back. */
export function useLetGo(letGo: () => void) {
  const leaps = useContext(LeapsContext)
  const onLeap = useEffectEvent(letGo)
  useEffect(() => {
    if (leaps > 0) onLeap()
  }, [leaps])
}
