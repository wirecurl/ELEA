import { createContext, type RefObject, useEffect, useRef } from 'react'

import { SELECT_ALL_KEY } from '@/lib/selection'
import { isForText, isShortcut, ownsKeys } from '@/lib/shortcuts'

/** Whether the marked text spans every photo. The grid itself is no measure: browsers end the mark at its last text. */
const isMarked = (grid: HTMLElement | null) => {
  const marked = getSelection()
  const photos = [...(grid?.querySelectorAll('[data-asset-id]') ?? [])]
  return marked !== null && photos.length > 0 && photos.every((photo) => marked.containsNode(photo))
}

/** Picks everything the grid around it shows; `done` once all of it is picked. Missing where nothing can be picked. */
export const SelectAllContext = createContext<{ start: () => void; done: boolean } | undefined>(undefined)

/** Has the key to select all call `start`, except where it is for text. */
export function useSelectAllKey({
  grid,
  enabled,
  start,
}: {
  grid: RefObject<HTMLElement | null>
  enabled: boolean
  start: () => void
}) {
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
}
