/** The assets a user picked in a grid, and where a range starts. */
export interface Selection {
  ids: ReadonlySet<string>
  /** The asset last picked on its own; Shift extends from here. */
  anchor?: string
  /** What the last range from the anchor added; the next range from it replaces this. */
  range?: ReadonlySet<string>
}

/** Picks everything a grid shows, named as in `aria-keyshortcuts`. */
export const SELECT_ALL_KEY = 'Control+A'

export const EMPTY_SELECTION: Selection = { ids: new Set() }

/** Picks an asset or puts it back, and starts the next range there. */
export function toggle({ ids }: Selection, id: string): Selection {
  const next = new Set(ids)
  if (!next.delete(id)) next.add(id)
  return { ids: next, anchor: id }
}

/**
 * Picks every asset from the anchor to `id` in the grid's `order`, keeping what was picked before the last range, so
 * a range shrinks again as it is moved back. Without an anchor in the order it starts at `from`, or picks `id` alone.
 */
export function extend(selection: Selection, id: string, order: readonly string[], from?: string): Selection {
  const anchored = selection.anchor !== undefined && order.includes(selection.anchor)
  const anchor = anchored ? selection.anchor : from
  const start = anchor === undefined ? -1 : order.indexOf(anchor)
  const end = order.indexOf(id)
  if (start < 0 || end < 0) return toggle(selection, id)
  const range = new Set(order.slice(Math.min(start, end), Math.max(start, end) + 1))
  const next = new Set(selection.ids)
  if (anchored) for (const previous of selection.range ?? []) next.delete(previous)
  for (const picked of range) next.add(picked)
  return { ids: next, anchor, range }
}

/** Picks all of `ids`, or puts them all back when they are all picked already. */
export function toggleAll(selection: Selection, ids: readonly string[]): Selection {
  const next = new Set(selection.ids)
  if (ids.every((id) => next.has(id))) for (const id of ids) next.delete(id)
  else for (const id of ids) next.add(id)
  return { ids: next, anchor: selection.anchor }
}

/** Drops assets the grid no longer shows, such as those just archived or trashed elsewhere. */
export function keepShown(selection: Selection, shown: (id: string) => boolean): Selection {
  if ([...selection.ids].every(shown)) return selection
  const ids = new Set([...selection.ids].filter(shown))
  const range = selection.range && new Set([...selection.range].filter(shown))
  return {
    ids,
    anchor: selection.anchor !== undefined && shown(selection.anchor) ? selection.anchor : undefined,
    range,
  }
}
