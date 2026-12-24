import { createContext, type RefObject, useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'

import { SELECT_ALL_KEY } from '@/lib/selection'
import { isForText, isShortcut, ownsKeys } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

/** Whether the marked text spans every photo. The grid itself is no measure: browsers end the mark at its last text. */
const isMarked = (grid: HTMLElement | null) => {
  const marked = getSelection()
  const photos = [...(grid?.querySelectorAll('[data-asset-id]') ?? [])]
  return marked !== null && photos.length > 0 && photos.every((photo) => marked.containsNode(photo))
}

/** Picks everything the grid around it shows; `done` once all of it is picked. Missing where nothing can be picked. */
export const SelectAllContext = createContext<{ start: () => void; done: boolean } | undefined>(undefined)

/**
 * Picks everything a grid shows, by its key too. While the grid is not `complete`, nothing is picked: `waiting` then
 * asks it to load the rest, and only all of it is picked, so a selection is never less than it says.
 */
export function useSelectAll({
  grid,
  enabled,
  complete,
  failed = false,
  onWait,
  onPick,
}: {
  grid: RefObject<HTMLElement | null>
  enabled: boolean
  complete: boolean
  /** Whether something could not be loaded, which ends the waiting; for a grid that then stays. */
  failed?: boolean
  /** Called when the waiting begins, to try again what failed before. */
  onWait?: () => void
  onPick: () => void
}) {
  const [waiting, setWaiting] = useState(false)
  if (waiting && complete) {
    setWaiting(false)
    onPick()
  }
  const [failures, setFailures] = useState(0)
  if (waiting && !complete && failed) {
    setWaiting(false)
    setFailures(failures + 1)
  }
  useEffect(() => {
    if (failures > 0) toast.error(m.selection_all_failed())
  }, [failures])

  const start = () => {
    if (complete) onPick()
    else if (!waiting) {
      onWait?.()
      setWaiting(true)
    }
  }
  const take = useRef<(event: KeyboardEvent) => void>(undefined)
  useEffect(() => {
    take.current = (event) => {
      if (!enabled || event.defaultPrevented || !isShortcut(event, SELECT_ALL_KEY)) return
      // Under a dialog the grid is hidden from assistive technology, and its keys are the dialog's wherever the focus is.
      if (ownsKeys(event.target) || grid.current?.closest('[aria-hidden="true"], [inert]')) return
      // With the whole page marked already, as by the same key in a dialog, there is nothing left for the browser to do.
      if (isForText(event) && !isMarked(grid.current)) return
      event.preventDefault()
      getSelection()?.removeAllRanges()
      start()
    }
  })
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => take.current?.(event)
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [])
  return { waiting, start, stop: () => setWaiting(false) }
}
