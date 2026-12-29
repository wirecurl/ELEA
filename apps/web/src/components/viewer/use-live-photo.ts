import { type RefObject, useEffect, useRef, useState } from 'react'

import { useMediaUrls, videoSources } from '@/components/media-urls'
import { useVideo, type VideoState } from '@/lib/video'

type Motion = 'still' | 'hover' | 'once'

/** A Live Photo's motion: its badge asks for it, the stage plays it over the still. */
export interface LivePhoto {
  /** The address of the motion once it is wanted and may play. */
  src: string | undefined
  motion: Motion
  state: VideoState
  /** Whether the motion covers the still. */
  moving: boolean
  setMoving: (moving: boolean) => void
  video: RefObject<HTMLVideoElement | null>
  play: (how: Motion) => void
  stop: () => void
  /** The browser cannot play what is at `src`. */
  fail: () => void
}

/**
 * The motion of the Live Photo `assetId`, when `enabled`. The video is asked for only when it is first wanted, and
 * stops when another asset shows.
 */
export function useLivePhoto(assetId: string, enabled: boolean): LivePhoto | undefined {
  const [shown, setShown] = useState<{ assetId: string; motion: Motion; wanted: boolean }>({
    assetId,
    motion: 'still',
    wanted: false,
  })
  const [moving, setMoving] = useState(false)
  if (shown.assetId !== assetId) {
    setShown({ assetId, motion: 'still', wanted: false })
    setMoving(false)
  }
  const video = useRef<HTMLVideoElement>(null)
  const sources = videoSources(useMediaUrls(), assetId, {})
  const { state, src, fail, retry } = useVideo(enabled && shown.wanted ? sources : undefined)
  const { motion } = shown

  useEffect(() => {
    const element = video.current
    if (!element) return
    if (motion === 'still') {
      element.pause()
      return
    }
    element.currentTime = 0
    element.play().catch((error: unknown) => {
      // Anything else ends in the error of the element, after which another version may play.
      const isRefused = error instanceof DOMException && error.name === 'NotAllowedError'
      if (isRefused) setShown((current) => ({ ...current, motion: 'still' }))
    })
  }, [motion, src])

  if (!enabled) return undefined
  return {
    src,
    motion,
    state,
    moving: moving && motion !== 'still',
    setMoving,
    video,
    play: (how) => {
      if (state.status === 'failed') retry()
      setShown((current) => ({ ...current, wanted: true, motion: how }))
    },
    stop: () => setShown((current) => ({ ...current, motion: 'still' })),
    fail,
  }
}
