import { type RefObject, useEffect, useRef, useState } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { browserCodecs, useVideo, type VideoState } from '@/lib/video'

type Motion = 'still' | 'hover' | 'once'

/** A Live Photo's motion: its badge asks for it, the stage plays it over the still. */
export interface LivePhoto {
  url: string
  motion: Motion
  state: VideoState
  video: RefObject<HTMLVideoElement | null>
  play: (how: Motion) => void
  stop: () => void
  retry: () => void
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
  if (shown.assetId !== assetId) setShown({ assetId, motion: 'still', wanted: false })
  const video = useRef<HTMLVideoElement>(null)
  const url = useMediaUrls().video(assetId, browserCodecs())
  const { state, retry } = useVideo(enabled && shown.wanted ? url : undefined)
  const { motion } = shown

  useEffect(() => {
    const element = video.current
    if (!element) return
    if (motion === 'still') {
      element.pause()
      return
    }
    element.currentTime = 0
    element.play().catch(() => setShown((current) => ({ ...current, motion: 'still' })))
  }, [motion, state.status])

  if (!enabled) return undefined
  return {
    url,
    motion,
    state,
    video,
    play: (how) => {
      if (state.status === 'failed') retry()
      setShown((current) => ({ ...current, wanted: true, motion: how }))
    },
    stop: () => setShown((current) => ({ ...current, motion: 'still' })),
    retry,
  }
}
