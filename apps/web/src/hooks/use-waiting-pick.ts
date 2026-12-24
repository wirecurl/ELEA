import { useEffect, useState } from 'react'
import { toast } from 'sonner'

import { m } from '@/paraglide/messages'

/** How far the photos to pick are loaded. */
export type LoadState = 'loaded' | 'pending' | 'failed'

/**
 * Picks photos of a grid that loads as it is looked through. Until all of them are loaded, nothing is picked:
 * `waiting` then says what the grid is to load, so a selection is never less than it says.
 */
export function useWaitingPick<T>({
  stateOf,
  onWait,
  onPick,
}: {
  stateOf: (what: T) => LoadState
  /** Called when the waiting begins, to try again what failed before. */
  onWait?: (what: T) => void
  onPick: (what: T) => void
}) {
  const [request, setRequest] = useState<{ what: T }>()
  const [failures, setFailures] = useState(0)
  const state = request && stateOf(request.what)
  if (request && state !== 'pending') {
    setRequest(undefined)
    if (state === 'loaded') onPick(request.what)
    else setFailures(failures + 1)
  }
  useEffect(() => {
    if (failures > 0) toast.error(m.selection_all_failed())
  }, [failures])

  const start = (what: T) => {
    if (stateOf(what) === 'loaded') onPick(what)
    else {
      onWait?.(what)
      setRequest({ what })
    }
  }
  return { waiting: request?.what, start, stop: () => setRequest(undefined) }
}
