import { copiesProgress } from '@/lib/api/endpoints'
import { isTransient, takesNothing } from '@/lib/api/client'
import type { CopyProgress } from '@/lib/api/schema.gen'

/** The level of `copying` from which on a server makes copies to pass on. */
export const COPYING = 1
/** The same for several versions of one photo. */
export const COPY_VERSIONS_SINCE = 2

/** The most characters of the text on a copy, as the server counts them. */
export const MAX_TEXT = 80
export const textLength = (text: string) => [...text.trim()].length

/** The longer side of a photo's copy in pixels; the full size is that of the photo. */
export const SIDES = ['2048', '4096', 'full'] as const
export type Side = (typeof SIDES)[number]
export const longestSide = (side: Side) => (side === 'full' ? undefined : Number(side))

/** How the user wanted copies last, for the next ones. Whether they keep the place is asked anew every time. */
export interface Choice {
  side: Side
  text: string
}

const CHOICE_KEY = 'elea-copies'
const FIRST: Choice = { side: '2048', text: '' }

export function loadChoice(): Choice {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(CHOICE_KEY) ?? 'null')
    if (typeof saved !== 'object' || saved === null) return FIRST
    const side = 'side' in saved ? SIDES.find((known) => known === saved.side) : undefined
    const text = 'text' in saved && typeof saved.text === 'string' ? saved.text : FIRST.text
    return { side: side ?? FIRST.side, text }
  } catch {
    return FIRST
  }
}

export function saveChoice({ side, text }: Choice): void {
  try {
    localStorage.setItem(CHOICE_KEY, JSON.stringify({ side, text }))
  } catch {
    // Storage is unavailable; the next copies start from the defaults.
  }
}

/** Forgets the choice, when the user signs out. */
export function forgetChoice(): void {
  try {
    localStorage.removeItem(CHOICE_KEY)
  } catch {
    // Storage is unavailable, so there is nothing in it.
  }
}

/**
 * How long until the next question; what takes long is asked for less often. A browser stretches the wait of a tab in
 * the background to a minute, which still leaves half of the server's patience.
 */
const FIRST_WAIT_MS = 500
const LONGEST_WAIT_MS = 5_000
/** Without an answer for so long, the server has given the copies up. */
const PATIENCE_MS = 2 * 60 * 1_000

/** How many the server is done with. */
export const doneOf = ({ made, failed, failedVersions = [] }: CopyProgress) =>
  made + failed.length + failedVersions.length

export const isMade = (progress: CopyProgress) => doneOf(progress) >= progress.total

/** Until the next question is due, somebody looks at the page again or the signal ends it. */
const pause = (wait: number, signal: AbortSignal) =>
  new Promise<void>((resolve) => {
    const look = () => {
      if (document.visibilityState === 'visible') end()
    }
    const end = () => {
      clearTimeout(timer)
      document.removeEventListener('visibilitychange', look)
      signal.removeEventListener('abort', end)
      resolve()
    }
    const timer = setTimeout(end, wait)
    document.addEventListener('visibilitychange', look)
    signal.addEventListener('abort', end)
  })

/**
 * Asks how far the copies are until all are done, and tells `onProgress` each time. Answers nothing once the signal ends
 * it. A connection that is gone for a while does not.
 */
export async function awaitCopies(
  id: string,
  signal: AbortSignal,
  onProgress: (progress: CopyProgress) => void,
): Promise<CopyProgress | undefined> {
  let silentSince: number | undefined
  for (let wait = FIRST_WAIT_MS; ; wait = Math.min(LONGEST_WAIT_MS, wait * 1.5)) {
    try {
      const progress = await copiesProgress(id, signal)
      if (signal.aborted) return undefined
      silentSince = undefined
      if (isMade(progress)) return progress
      onProgress(progress)
    } catch (error) {
      if (signal.aborted) return undefined
      if (!isTransient(error) || takesNothing(error)) throw error
      silentSince ??= Date.now()
      if (Date.now() - silentSince >= PATIENCE_MS) throw error
    }
    await pause(wait, signal)
    if (signal.aborted) return undefined
  }
}
