import { type RefObject, useLayoutEffect, useRef } from 'react'

import { offsetOf, slideStart, viewerMotion } from './motion'

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/**
 * Slides the `track` over to what is `shown` next, from where a drag has left it. The answer tells, just before that is
 * shown, that it comes from a side; without it, it is there at once.
 */
export function useSlide(
  { stage, track }: { stage: RefObject<HTMLElement | null>; track: RefObject<HTMLElement | null> },
  shown: string,
): (towards: 'previous' | 'next') => void {
  const start = useRef<number>(undefined)
  useLayoutEffect(() => {
    const from = start.current
    start.current = undefined
    const moving = track.current
    const sliding = stage.current
    if (!moving || !sliding) return
    for (const animation of moving.getAnimations()) animation.cancel()
    moving.style.removeProperty('transform')
    sliding.removeAttribute('data-sliding')
    if (from === undefined || reducedMotion()) return
    sliding.setAttribute('data-sliding', '')
    const motion = viewerMotion()
    void moving
      .animate([{ transform: `translateX(${from}px)` }, { transform: 'none' }], {
        duration: motion.slide,
        easing: motion.sliding,
      })
      .finished.then(
        () => sliding.removeAttribute('data-sliding'),
        () => undefined,
      )
  }, [shown, stage, track])

  return (towards) => {
    const width = stage.current?.clientWidth
    if (track.current && stage.current && width)
      start.current = slideStart(towards, offsetOf(track.current, stage.current), width)
  }
}
