import { useCallback, useMemo, useState } from 'react'

import { EMPTY_SELECTION, extend, keepShown, type Selection, toggle, toggleAll } from '@/lib/selection'

/** The assets picked in a grid that shows `order`; those that leave the grid leave the selection. */
export function useSelection(order: readonly string[]) {
  const [selection, setSelection] = useState<Selection>(EMPTY_SELECTION)
  const shown = useMemo(() => new Set(order), [order])
  // Adjusted while rendering, so a tile that is gone is never shown as picked, not even for one frame.
  const [shownBefore, setShownBefore] = useState(shown)
  if (shown !== shownBefore) {
    setShownBefore(shown)
    setSelection(keepShown(selection, (id) => shown.has(id)))
  }
  const clear = useCallback(() => setSelection(EMPTY_SELECTION), [])
  /** Picks `id`, or with `range` everything from the anchor to it; `from` stands in for a missing anchor. */
  const pick = useCallback(
    (id: string, range: boolean, from?: string) =>
      setSelection((current) => (range ? extend(current, id, order, from) : toggle(current, id))),
    [order],
  )
  const pickAll = useCallback((ids: readonly string[]) => setSelection((current) => toggleAll(current, ids)), [])
  /** Picks everything the grid shows. */
  const pickEverything = useCallback(() => setSelection(({ anchor }) => ({ ids: new Set(order), anchor })), [order])
  return { selection, pick, pickAll, pickEverything, clear }
}
