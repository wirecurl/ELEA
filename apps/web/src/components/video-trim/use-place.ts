import { type RefObject, useEffect, useRef, useState } from 'react'

/** Where the video in `ref` is, in milliseconds, and how to go elsewhere, also many times a second as in a drag. */
export function usePlace(ref: RefObject<HTMLVideoElement | null>, playing: boolean) {
  const [placeMs, setPlaceMs] = useState(0)
  // Where to go once the picture on the way is there: a browser that is always sent on never shows one.
  const next = useRef<number>(undefined)

  const goTo = (target: number) => {
    setPlaceMs(target)
    const video = ref.current
    if (!video) return
    if (video.seeking) next.current = target
    else video.currentTime = target / 1000
  }

  useEffect(() => {
    if (!playing) return
    let frame = requestAnimationFrame(function follow() {
      if (ref.current) setPlaceMs(ref.current.currentTime * 1000)
      frame = requestAnimationFrame(follow)
    })
    return () => cancelAnimationFrame(frame)
  }, [ref, playing])

  return {
    placeMs,
    goTo,
    onSeeked: () => {
      const target = next.current
      next.current = undefined
      if (target !== undefined) goTo(target)
      // Playing on from the start, or stopped at the end.
      else if (ref.current) setPlaceMs(ref.current.currentTime * 1000)
    },
  }
}
