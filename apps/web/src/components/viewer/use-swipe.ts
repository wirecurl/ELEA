import { type PointerEvent, type RefObject, useRef } from 'react'

import {
  dismissPlacement,
  isTap,
  lockAxis,
  onVideoControls,
  resist,
  type Sample,
  swipeOutcome,
  velocity,
} from './gestures'
import { offsetOf, viewerMotion } from './motion'

/** The parts of the viewer a swipe moves. */
export interface SwipeParts {
  stage: RefObject<HTMLElement | null>
  /** The photo between its neighbours, which a swipe across moves. */
  track: RefObject<HTMLElement | null>
  /** The photo's box, which a swipe down moves and shrinks, while the ground and the controls fade. */
  frame: RefObject<HTMLElement | null>
  ground: RefObject<HTMLElement | null>
  controls: RefObject<HTMLElement | null>
}

interface Drag {
  pointerId: number
  samples: Sample[]
  /** Whether it went down on a button over the photo, which takes the tap for itself. */
  onButton: boolean
  axis?: 'x' | 'y'
  /** Where the track was when a slide under way was caught. */
  caught?: number
}

/** Enough samples to measure the speed at the end of a drag. */
const KEPT_SAMPLES = 16

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

const sample = (event: PointerEvent): Sample => ({ x: event.clientX, y: event.clientY, time: event.timeStamp })

const SPRUNG: ('transform' | 'opacity')[] = ['transform', 'opacity']

/** Moves `element` back from where a drag left it to where it belongs. */
function springBack(element: HTMLElement | null) {
  if (!element) return
  const from: Keyframe = {}
  const to: Keyframe = {}
  for (const property of SPRUNG) {
    const value = element.style.getPropertyValue(property)
    if (!value) continue
    from[property] = value
    to[property] = property === 'opacity' ? '1' : 'none'
    element.style.removeProperty(property)
  }
  if (Object.keys(from).length > 0 && !reducedMotion()) {
    const motion = viewerMotion()
    element.animate([from, to], { duration: motion.spring, easing: motion.sliding })
  }
}

/** Stops a slide or a spring back of `track` where it is, for a finger to take it on; says where that is. */
function catchSlide(track: HTMLElement | null, stage: HTMLElement | null) {
  const moving = track?.getAnimations() ?? []
  if (!track || !stage || moving.length === 0) return undefined
  const offset = offsetOf(track, stage)
  for (const animation of moving) animation.cancel()
  track.style.setProperty('transform', `translateX(${offset}px)`)
  return offset
}

/**
 * Swipes with a finger on the photo: across, the photo follows and moves on to a neighbour once it went far enough;
 * down, it shrinks as it follows and closes the viewer; a tap is a tap. A second finger ends the swipe, and while
 * `swipes` is off, as it is for a zoomed photo, only taps count. Gestures that start on the control bar at the foot
 * of a video are the video's.
 */
export function useSwipe(
  parts: SwipeParts,
  {
    swipes,
    previous,
    next,
    onStep,
    onDismiss,
    onTap,
  }: {
    swipes: boolean
    previous: boolean
    next: boolean
    onStep: (towards: 'previous' | 'next') => void
    onDismiss: () => void
    onTap: (tap: Sample) => void
  },
) {
  const drag = useRef<Drag>(undefined)

  const move = (current: Drag) => {
    const [first] = current.samples
    const last = current.samples.at(-1)
    const stage = parts.stage.current
    if (!first || !last || !stage) return
    const dx = last.x - first.x
    const dy = last.y - first.y
    if (current.axis === 'x') {
      stage.setAttribute('data-sliding', '')
      const across = (current.caught ?? 0) + resist(dx, dx < 0 ? next : previous)
      parts.track.current?.style.setProperty('transform', `translateX(${across}px)`)
      return
    }
    const frame = parts.frame.current
    if (!frame) return
    const placed = dismissPlacement(dx, dy, frame.offsetWidth, frame.offsetHeight, stage.clientHeight)
    frame.style.setProperty('transform', `translate(${placed.x}px, ${placed.y}px) scale(${placed.scale})`)
    for (const faded of [parts.ground.current, parts.controls.current])
      faded?.style.setProperty('opacity', String(1 - placed.progress))
  }

  const release = () => {
    const stage = parts.stage.current
    springBack(parts.track.current)
    springBack(parts.frame.current)
    springBack(parts.ground.current)
    springBack(parts.controls.current)
    const slide = parts.track.current?.getAnimations().at(-1)
    if (!slide) stage?.removeAttribute('data-sliding')
    else
      void slide.finished.then(
        () => stage?.removeAttribute('data-sliding'),
        () => undefined,
      )
  }

  const end = (event: PointerEvent, lifted: boolean) => {
    const current = drag.current
    if (current?.pointerId !== event.pointerId) return
    drag.current = undefined
    current.samples.push(sample(event))
    const [first] = current.samples
    const last = current.samples.at(-1)
    const stage = parts.stage.current
    if (!first || !last || !stage) return
    if (!current.axis) {
      if (lifted && !current.onButton && isTap(first, last)) onTap(last)
      if (current.caught !== undefined) release()
      return
    }
    const outcome = lifted
      ? swipeOutcome({
          axis: current.axis,
          dx: last.x - first.x,
          dy: last.y - first.y,
          speed: velocity(current.samples),
          width: stage.clientWidth,
          height: stage.clientHeight,
          previous,
          next,
        })
      : 'stay'
    if (outcome === 'close') onDismiss()
    else if (outcome === 'stay') release()
    else onStep(outcome)
  }

  return {
    /** Lets go of the photo, as when a held finger opened a menu. */
    cancel: () => {
      if (!drag.current) return
      drag.current = undefined
      release()
    },
    onPointerDown: (event: PointerEvent) => {
      if (drag.current) {
        // A second finger is no swipe.
        drag.current = undefined
        release()
        return
      }
      if (event.pointerType !== 'touch' || !event.isPrimary) return
      const video = event.target instanceof Element ? event.target.closest('video[controls]') : null
      if (video && onVideoControls(event.clientY, video.getBoundingClientRect())) return
      drag.current = {
        pointerId: event.pointerId,
        samples: [sample(event)],
        onButton: event.target instanceof Element && event.target.closest('button, a') !== null,
        caught: catchSlide(parts.track.current, parts.stage.current),
      }
    },
    onPointerMove: (event: PointerEvent) => {
      const current = drag.current
      if (current?.pointerId !== event.pointerId) return
      current.samples.push(sample(event))
      if (current.samples.length > KEPT_SAMPLES) current.samples.splice(1, 1)
      const [first] = current.samples
      if (!current.axis && first && swipes) current.axis = lockAxis(event.clientX - first.x, event.clientY - first.y)
      if (current.axis) move(current)
    },
    onPointerUp: (event: PointerEvent) => end(event, true),
    onPointerCancel: (event: PointerEvent) => end(event, false),
  }
}
