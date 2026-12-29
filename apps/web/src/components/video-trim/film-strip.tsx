import { useEffect, useRef } from 'react'

/** How high the pictures are drawn, twice what they are shown at. */
const HEIGHT = 112
/** The most pictures, for each of which the browser fetches a piece of the video. */
const MOST = 24
/** How long the browser may take for a picture before the strip does without the rest. */
const PATIENCE_MS = 15_000

function once(video: HTMLVideoElement, event: 'loadeddata' | 'seeked', signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    const heard = new AbortController()
    const { signal: until } = heard
    const settle = (end: () => void) => () => {
      heard.abort()
      clearTimeout(timer)
      end()
    }
    const fail = settle(() => reject(new Error(`the video gave no picture: ${event}`)))
    const timer = setTimeout(fail, PATIENCE_MS)
    video.addEventListener(event, settle(resolve), { signal: until })
    video.addEventListener('error', fail, { signal: until })
    signal.addEventListener('abort', fail, { signal: until })
  })
}

/** Draws pictures of the video into the canvas beside each other, one after the other. */
async function draw(canvas: HTMLCanvasElement, src: string, signal: AbortSignal) {
  const video = document.createElement('video')
  video.muted = true
  video.preload = 'auto'
  video.src = src
  try {
    await once(video, 'loadeddata', signal)
    const { videoWidth, videoHeight, duration } = video
    const context = canvas.getContext('2d')
    if (!context || !videoWidth || !videoHeight || !Number.isFinite(duration)) return
    const shape = canvas.clientWidth / canvas.clientHeight
    const count = Math.min(MOST, Math.max(1, Math.round((shape * videoHeight) / videoWidth)))
    canvas.height = HEIGHT
    canvas.width = HEIGHT * shape
    const width = canvas.width / count
    // The part of a picture that fills its place.
    const cut = Math.min(videoWidth, (videoHeight * width) / HEIGHT)
    for (let index = 0; index < count; index += 1) {
      video.currentTime = ((index + 0.5) / count) * duration
      await once(video, 'seeked', signal)
      context.drawImage(video, (videoWidth - cut) / 2, 0, cut, videoHeight, index * width, 0, width, HEIGHT)
    }
  } finally {
    // Else the browser goes on loading it.
    video.removeAttribute('src')
    video.load()
  }
}

/** Pictures of a video from its beginning to its end, which fill up from the left; it can do without them. */
export function FilmStrip({ src }: { src: string | undefined }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    if (!src || !canvas.current) return
    const controller = new AbortController()
    draw(canvas.current, src, controller.signal).catch(() => undefined)
    return () => controller.abort()
  }, [src])
  return <canvas ref={canvas} aria-hidden className="size-full" />
}
