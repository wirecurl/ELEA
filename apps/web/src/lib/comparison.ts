import { fitted } from './zoom'

export const COMPARE_KEY = 'K'

/** How many photos are compared at once. */
export const LEAST_COMPARED = 2
export const MOST_COMPARED = 12

/** The photos of a comparison and what was done with them so far, which changes nothing in the library. */
export interface Comparison {
  /** All of them, in the order they are numbered. */
  ids: readonly string[]
  /** Those taken out, the last one last. */
  out: readonly string[]
  /** The photo the keys act on, and its place among those shown, which counts once the photo is gone. */
  focus: { id: string | undefined; index: number }
  /** The photos that had the focus, the last one first. */
  recent: readonly string[]
  /** The first photo on screen, where there is not room for all. */
  first: number
}

/** Begins with the focus on the photo `from`, or else on the first. */
export function compare(ids: readonly string[], from?: string): Comparison {
  const index = from === undefined ? 0 : Math.max(0, ids.indexOf(from))
  return { ids, out: [], focus: { id: ids[index], index }, recent: [], first: index }
}

/** The photos that are compared: neither taken out nor `gone` from the library meanwhile. */
export const comparedOf = ({ ids, out }: Comparison, gone: ReadonlySet<string>): string[] =>
  ids.filter((id) => !out.includes(id) && !gone.has(id))

/** The index of the photo with the focus among those `shown`, -1 without any. */
export function focusIndex({ focus }: Comparison, shown: readonly string[]): number {
  const found = focus.id === undefined ? -1 : shown.indexOf(focus.id)
  return found >= 0 ? found : Math.min(focus.index, shown.length - 1)
}

/** The first of the photos on screen, where there is room for `room` of `count`. */
export const firstOnScreen = ({ first }: Pick<Comparison, 'first'>, count: number, room: number) =>
  Math.min(first, Math.max(0, count - room))

/** Gives a photo the focus and brings it on screen. */
export function focusOn(comparison: Comparison, shown: readonly string[], id: string, room: number): Comparison {
  const index = shown.indexOf(id)
  if (index < 0) return comparison
  const start = firstOnScreen(comparison, shown.length, room)
  const before = comparison.focus.id
  return {
    ...comparison,
    focus: { id, index },
    recent: [...new Set([id, ...(before === undefined ? [] : [before]), ...comparison.recent])],
    first: Math.max(Math.min(start, index), index - room + 1),
  }
}

/** Goes on to the next photos the screen has room for, or back; the last ones fill it. */
export function turnTo(comparison: Comparison, shown: readonly string[], towards: 1 | -1, room: number): Comparison {
  const start = firstOnScreen(comparison, shown.length, room)
  const first = firstOnScreen({ first: Math.max(0, start + towards * room) }, shown.length, room)
  const id = shown[first]
  return id === undefined || first === start ? comparison : focusOn({ ...comparison, first }, shown, id, room)
}

/** Takes a photo out; the last one stays. The next one takes its place and the focus it had. */
export function takeOut(comparison: Comparison, shown: readonly string[], id: string): Comparison {
  const index = shown.indexOf(id)
  if (index < 0 || shown.length === 1) return comparison
  const focused = shown[focusIndex(comparison, shown)]
  const left = shown.filter((other) => other !== id)
  const next = focused === undefined || focused === id ? left[Math.min(index, left.length - 1)] : focused
  return {
    ...comparison,
    out: [...comparison.out, id],
    focus: { id: next, index: next === undefined ? 0 : left.indexOf(next) },
  }
}

/** Puts a photo back to where it was, with the focus. */
export function bringBack(
  comparison: Comparison,
  gone: ReadonlySet<string>,
  id: string | undefined,
  room: number,
): Comparison {
  if (id === undefined || !comparison.out.includes(id)) return comparison
  const back = { ...comparison, out: comparison.out.filter((other) => other !== id) }
  return focusOn(back, comparedOf(back, gone), id, room)
}

const STEPS: Partial<Record<string, (columns: number) => number>> = {
  ArrowLeft: () => -1,
  ArrowRight: () => 1,
  ArrowUp: (columns) => -columns,
  ArrowDown: (columns) => columns,
}

/** Where an arrow key leads from `index` among `count` photos in `columns`; `undefined` for any other key. */
export function indexAfter(key: string, index: number, count: number, columns: number): number | undefined {
  const step = STEPS[key]?.(columns)
  if (step === undefined) return undefined
  const target = index + step
  if (target < 0) return index
  if (target < count) return target
  // From the row above a shorter last one, down leads to its end.
  const lastRow = Math.floor((count - 1) / columns)
  return Math.floor(index / columns) < lastRow ? count - 1 : index
}

export interface Arrangement {
  columns: number
  /** The size of the pane of each photo. */
  width: number
  height: number
}

/** Panes of one size, as many in a row as shows photos of these aspect ratios largest in the room, `gap` apart. */
export function arrange(room: { width: number; height: number }, aspects: readonly number[], gap: number): Arrangement {
  const count = Math.max(1, aspects.length)
  const inColumns = (columns: number): Arrangement => {
    const rows = Math.ceil(count / columns)
    return {
      columns,
      width: Math.max(0, Math.floor((room.width - gap * (columns - 1)) / columns)),
      height: Math.max(0, Math.floor((room.height - gap * (rows - 1)) / rows)),
    }
  }
  const area = ({ width, height }: Arrangement) =>
    aspects.reduce((sum, aspect) => {
      const size = fitted({ width, height, aspect })
      return sum + size.width * size.height
    }, 0)
  return Array.from({ length: count }, (_, index) => inColumns(index + 1)).reduce((best, next) =>
    area(next) > area(best) ? next : best,
  )
}

/**
 * The most pixels at full size at once. A browser may hold four bytes for each while the photo shows, which makes
 * 2.3 GB for twelve photos of 48 megapixels.
 */
export const MOST_PIXELS = 300_000_000

/**
 * The photos there is memory for at full size: that with the focus in any case, then those that had it last, then the
 * others in their order.
 */
export function atFullSize(
  photos: readonly { id: string; pixels: { width: number; height: number } }[],
  recent: readonly string[],
  most = MOST_PIXELS,
): ReadonlySet<string> {
  const rank = ({ id }: { id: string }) => {
    const index = recent.indexOf(id)
    return index < 0 ? recent.length : index
  }
  const full = new Set<string>()
  let taken = 0
  for (const { id, pixels } of photos.toSorted((a, b) => rank(a) - rank(b))) {
    taken += pixels.width * pixels.height
    if (full.size > 0 && taken > most) break
    full.add(id)
  }
  return full
}
