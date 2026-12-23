import type { GridAsset } from '@/lib/timeline/layout'

export const SLIDESHOW_KEY = 'S'

/** What the slideshow needs of an asset. */
export type Slide = Pick<GridAsset, 'id' | 'kind' | 'livePhoto' | 'thumbhash' | 'capture' | 'favourite'>

/** How long a photo may stay, in seconds. */
export const SECONDS = [3, 5, 10, 30] as const
export type Seconds = (typeof SECONDS)[number]
const DEFAULT: Seconds = 5
const STORAGE_KEY = 'elea-slideshow-seconds'

/** How long a photo stays, as the user chose it last in this browser. */
export function loadSeconds(): Seconds {
  try {
    const saved = localStorage.getItem(STORAGE_KEY)
    return SECONDS.find((seconds) => String(seconds) === saved) ?? DEFAULT
  } catch {
    return DEFAULT
  }
}

/** Saves the choice; without storage it lasts as long as the slideshow. */
export function saveSeconds(seconds: Seconds): void {
  try {
    if (seconds === DEFAULT) localStorage.removeItem(STORAGE_KEY)
    else localStorage.setItem(STORAGE_KEY, String(seconds))
  } catch {
    // Storage is unavailable; the choice still applies to this slideshow.
  }
}

/** Where the slideshow is: at an asset, and at its place, which counts once the asset is gone. */
export interface Position {
  id: string | undefined
  index: number
}

/** The index of the slide shown at `position` among `slides`, which may have changed since; -1 without any. */
export function indexAt(slides: readonly Slide[], { id, index }: Position): number {
  const found = slides.findIndex((slide) => slide.id === id)
  return found >= 0 ? found : Math.min(index, slides.length - 1)
}
