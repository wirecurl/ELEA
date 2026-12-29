import { type SyntheticEvent, useEffect, useRef } from 'react'

import type { VideoTrim } from '@/lib/api/schema.gen'

type VideoEvent = SyntheticEvent<HTMLVideoElement>

/** How far beside the part a video may be after it was told to go to its edge. */
const TOLERANCE = 0.02

/**
 * Handlers that keep a video which holds more than `part` to it: it stops at the end and plays from the start again.
 * With `strict` nothing beside it can be looked at either.
 */
export function usePart(part: VideoTrim | undefined, strict: boolean) {
  const latest = useRef(part)
  useEffect(() => {
    latest.current = part
  })

  const stopAtEnd = (video: HTMLVideoElement) => {
    if (!latest.current || video.paused) return
    const end = latest.current.endMs / 1000
    if (video.currentTime < end) return
    video.pause()
    video.currentTime = end
  }
  return {
    onPlay: ({ currentTarget: video }: VideoEvent) => {
      if (!latest.current) return
      const { startMs, endMs } = latest.current
      const isBeside = video.currentTime < startMs / 1000 - TOLERANCE || video.currentTime >= endMs / 1000 - TOLERANCE
      if (isBeside) video.currentTime = startMs / 1000
      // `timeupdate` comes only every quarter of a second.
      const watch = () => {
        stopAtEnd(video)
        if (!video.paused && video.isConnected) requestAnimationFrame(watch)
      }
      requestAnimationFrame(watch)
    },
    // Pages out of sight get no animation frames.
    onTimeUpdate: ({ currentTarget }: VideoEvent) => stopAtEnd(currentTarget),
    onSeeking: ({ currentTarget: video }: VideoEvent) => {
      if (!strict || !latest.current) return
      const [start, end] = [latest.current.startMs / 1000, latest.current.endMs / 1000]
      if (video.currentTime < start - TOLERANCE) video.currentTime = start
      else if (video.currentTime > end + TOLERANCE) video.currentTime = end
    },
  }
}
