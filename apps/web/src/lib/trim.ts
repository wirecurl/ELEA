import type { VideoExtent } from '@/lib/api/endpoints'
import type { AssetTrim, VideoTrim } from '@/lib/api/schema.gen'

/** From which `editing` of its server on videos can be trimmed. */
export const TRIMMING = 7

/** The least the server leaves of a video, in milliseconds. */
const LEAST_MS = 1000

/** How long at least the part of a video of this length is: a shorter one stays whole. */
export const leastOf = (durationMs: number) => Math.min(LEAST_MS, durationMs)

export const wholeOf = (durationMs: number): VideoTrim => ({ startMs: 0, endMs: durationMs })

export const isWhole = ({ startMs, endMs }: VideoTrim, durationMs: number) => startMs === 0 && endMs >= durationMs

export const sameTrim = (a: VideoTrim, b: VideoTrim) => a.startMs === b.startMs && a.endMs === b.endMs

const within = (value: number, low: number, high: number) => Math.round(Math.min(high, Math.max(low, value)))

/** The part with another start, as near to `startMs` as its end allows. */
export const startingAt = ({ endMs }: VideoTrim, startMs: number, durationMs: number): VideoTrim => ({
  startMs: within(startMs, 0, endMs - leastOf(durationMs)),
  endMs,
})

/** The part with another end, as near to `endMs` as its start allows. */
export const endingAt = ({ startMs }: VideoTrim, endMs: number, durationMs: number): VideoTrim => ({
  startMs,
  endMs: within(endMs, startMs + leastOf(durationMs), durationMs),
})

/** How a video plays. */
export interface Played {
  extent: VideoExtent
  /** Where in the whole video it begins, in milliseconds. */
  offsetMs: number
  /** The part to keep to, where the video holds more than is shown. */
  part?: VideoTrim
}

/** How a video of the user's libraries plays: from the part alone once the server made it, before from the whole. */
export function playedOf(trim: AssetTrim | null | undefined, version: string | null | undefined): Played {
  if (!trim) return { extent: { version }, offsetMs: 0 }
  const { startMs, endMs, renderingId } = trim
  if (renderingId) return { extent: { trim: renderingId }, offsetMs: startMs }
  return { extent: { whole: true }, offsetMs: 0, part: { startMs, endMs } }
}

/** From which on a later begin of the download is worth a word, in milliseconds. */
const NOTICED_MS = 100

/** How much later than chosen a download of the part begins, when that shows. */
export const delayOf = (trim: AssetTrim | null | undefined): number | undefined => {
  const delay = trim?.downloadDelayMs ?? 0
  return delay >= NOTICED_MS ? delay : undefined
}
