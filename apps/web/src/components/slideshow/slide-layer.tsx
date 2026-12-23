import { cn } from 'cn'
import { useEffect, useRef, useState } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { assetLabel } from '@/components/timeline/labels'
import type { Seconds, Slide } from '@/lib/slideshow'
import { browserCodecs, useVideo } from '@/lib/video'

/** Whether a slide shows, lies under the one that fades in over it, or is loading out of sight. */
export type Role = 'shown' | 'under' | 'ahead'

const prefersReducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/**
 * One photo or video on the whole screen, there before it shows so that it is decoded by then. A video plays to its
 * end, a Live Photo moves once and then stands still. While its video is not ready, a slide is a still.
 */
export function SlideLayer({
  slide,
  role,
  prepares,
  playing,
  seconds,
  muted,
  onReady,
  onFail,
  onDone,
  onSilenced,
}: {
  slide: Slide
  role: Role
  /** Whether it comes next, so that its video is asked for. */
  prepares: boolean
  playing: boolean
  seconds: Seconds
  muted: boolean
  onReady: (id: string) => void
  onFail: (id: string) => void
  /** It has shown for long enough. */
  onDone: () => void
  /** The browser plays no sound without the user asking for it again. */
  onSilenced: () => void
}) {
  const urls = useMediaUrls()
  const shown = role === 'shown'
  const isVideo = slide.kind === 'video'
  const moves = isVideo || (slide.livePhoto && !prefersReducedMotion())
  const videoUrl = urls.video(slide.id, browserCodecs())
  const { state } = useVideo(moves && (shown || prepares) ? videoUrl : undefined)
  const video = useRef<HTMLVideoElement>(null)
  const [over, setOver] = useState(false)
  const [timeUp, setTimeUp] = useState(false)
  const [visible, setVisible] = useState(false)

  // Shown again, it starts over.
  const [wasShown, setWasShown] = useState(shown)
  if (wasShown !== shown) {
    setWasShown(shown)
    if (shown) {
      setOver(false)
      setTimeUp(false)
      setVisible(false)
    }
  }

  const running = shown && moves && state.status === 'ready' && !over
  const latest = useRef({ onDone, onSilenced })
  useEffect(() => {
    latest.current = { onDone, onSilenced }
  })

  useEffect(() => {
    if (shown && running && video.current) video.current.currentTime = 0
  }, [shown, running])
  useEffect(() => {
    const element = video.current
    if (!element) return
    if (!running || !playing) {
      element.pause()
      return
    }
    element.play().catch((error: unknown) => {
      if (error instanceof DOMException && error.name === 'NotAllowedError' && !element.muted) {
        element.muted = true
        latest.current.onSilenced()
        element.play().catch(() => setOver(true))
      } else if (!(error instanceof DOMException && error.name === 'AbortError')) {
        setOver(true)
      }
    })
  }, [running, playing])

  useEffect(() => {
    if (!shown || !playing || timeUp) return
    const timer = setTimeout(() => setTimeUp(true), seconds * 1000)
    return () => clearTimeout(timer)
  }, [shown, playing, timeUp, seconds])
  const done = shown && playing && !running && (timeUp || (isVideo && over))
  useEffect(() => {
    if (done) latest.current.onDone()
  }, [done])

  return (
    <div
      role="img"
      aria-label={assetLabel(slide)}
      aria-hidden={!shown}
      data-slide={slide.id}
      data-role={role}
      className={cn(
        'absolute inset-0 bg-viewer',
        shown && 'z-10 animate-in duration-(--duration-crossfade) ease-linear fade-in',
        role === 'ahead' && 'opacity-0',
      )}
    >
      <img
        src={urls.preview(slide.id, slide.thumbhash)}
        alt=""
        draggable={false}
        onLoad={(event) => {
          // Out of sight, it would only be decoded once it fades in.
          const ready = () => onReady(slide.id)
          void event.currentTarget.decode().then(ready, ready)
        }}
        // A video can do without its poster.
        onError={() => (isVideo ? onReady(slide.id) : onFail(slide.id))}
        className="absolute inset-0 size-full object-contain"
      />
      {moves && state.status === 'ready' && (
        <video
          ref={video}
          src={videoUrl}
          muted={muted || !isVideo}
          playsInline
          preload="auto"
          aria-hidden
          onPlaying={() => setVisible(true)}
          onEnded={() => setOver(true)}
          onError={() => setOver(true)}
          className={cn(
            'absolute inset-0 size-full object-contain transition-opacity duration-200',
            // A Live Photo goes back to its still; a video stays at its last picture.
            visible && (isVideo || !over) ? 'opacity-100' : 'opacity-0',
          )}
        />
      )}
    </div>
  )
}
