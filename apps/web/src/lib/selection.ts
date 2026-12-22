/** The assets a user picked in a grid, and where a range starts. */
export interface Selection {
  ids: ReadonlySet<string>
  /** The asset last picked on its own; Shift extends from here. */
  anchor?: string
}

export const EMPTY_SELECTION: Selection = { ids: new Set() }

/** Picks an asset or puts it back, and starts the next range there. */
export function toggle({ ids }: Selection, id: string): Selection {
  const next = new Set(ids)
  if (!next.delete(id)) next.add(id)
  return { ids: next, anchor: id }
}

/**
 * Adds every asset from the anchor to `id` in the grid's `order`, keeping what was picked before. Without an anchor
 * in the order, it picks `id` alone.
 */
export function extend(selection: Selection, id: string, order: readonly string[]): Selection {
  const from = selection.anchor === undefined ? -1 : order.indexOf(selection.anchor)
  const to = order.indexOf(id)
  if (from < 0 || to < 0) return toggle(selection, id)
  const next = new Set(selection.ids)
  for (const picked of order.slice(Math.min(from, to), Math.max(from, to) + 1)) next.add(picked)
  return { ids: next, anchor: selection.anchor }
}

/** Drops assets the grid no longer shows, such as those just archived or trashed elsewhere. */
export function keepShown(selection: Selection, shown: (id: string) => boolean): Selection {
  if ([...selection.ids].every(shown)) return selection
  const ids = new Set([...selection.ids].filter(shown))
  return { ids, anchor: selection.anchor !== undefined && shown(selection.anchor) ? selection.anchor : undefined }
}
