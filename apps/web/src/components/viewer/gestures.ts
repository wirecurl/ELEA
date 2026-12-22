/** A pointer's position at a time, in pixels and milliseconds. */
export interface Sample {
  x: number
  y: number
  time: number
}

/** A touch that moved less than this is a tap, not a drag. */
export const TAP_SLOP = 10
/** A touch held longer than this is no tap. */
export const TAP_MS = 300

/** Whether a touch from `down` to `up` was a tap. */
export const isTap = (down: Sample, up: Sample) =>
  Math.hypot(up.x - down.x, up.y - down.y) < TAP_SLOP && up.time - down.time < TAP_MS

/** A second tap this soon after the first, in milliseconds, and this close to it, makes a double tap. */
export const DOUBLE_TAP_MS = 280
export const DOUBLE_TAP_SLOP = 32

/** Whether `tap` follows `first` closely enough to make a double tap. */
export const isDoubleTap = (first: Sample, tap: Sample) =>
  tap.time - first.time < DOUBLE_TAP_MS && Math.hypot(tap.x - first.x, tap.y - first.y) < DOUBLE_TAP_SLOP

/** The foot of a video this tall holds its own controls. */
export const VIDEO_CONTROLS = 64

/** Whether a touch at `y` falls on the controls at the foot of a video laid out at `rect`. */
export const onVideoControls = (y: number, rect: { top: number; height: number }) =>
  y >= rect.top + rect.height - VIDEO_CONTROLS

/** A drag decides its direction once it has moved this far. */
export const AXIS_SLOP = 10
/** A swipe across this share of the width moves on to the neighbour. */
export const STEP_SHARE = 0.25
/** A swipe down this share of the height closes the viewer. */
export const CLOSE_SHARE = 0.15
/** A flick at least this fast, in pixels per millisecond, and at least {@link FLICK_DISTANCE} long, counts as well. */
export const FLICK_SPEED = 0.4
export const FLICK_DISTANCE = 24
/** The drag towards a side without a neighbour moves the photo only this share of the way. */
export const RESISTANCE = 0.3
/** The photo shrinks by this share as it is dragged down all the way. */
export const DISMISS_SHRINK = 0.3
/** The velocity of a drag is measured over its last this many milliseconds. */
const VELOCITY_WINDOW_MS = 100

/** The direction a drag of `dx`, `dy` follows: across or down, once it has moved far enough to say. */
export function lockAxis(dx: number, dy: number): 'x' | 'y' | undefined {
  if (Math.hypot(dx, dy) < AXIS_SLOP) return undefined
  return Math.abs(dx) >= Math.abs(dy) ? 'x' : 'y'
}

/** How fast the pointer moved at the end of `samples`, oldest first, in pixels per millisecond. */
export function velocity(samples: readonly Sample[]): { x: number; y: number } {
  const last = samples.at(-1)
  const first = last && samples.find((sample) => last.time - sample.time <= VELOCITY_WINDOW_MS)
  if (!last || !first || last.time <= first.time) return { x: 0, y: 0 }
  const time = last.time - first.time
  return { x: (last.x - first.x) / time, y: (last.y - first.y) / time }
}

/** How far the photo follows a drag of `offset`: all the way when it can go there, else held back. */
export const resist = (offset: number, free: boolean) => (free ? offset : offset * RESISTANCE)

/** How far a drag down of `dy` has gone towards closing the viewer of `height`, from 0 to 1. */
export const dismissProgress = (dy: number, height: number) =>
  height > 0 ? Math.min(1, Math.max(0, dy / (height / 2))) : 0

/**
 * Where a photo of `width` by `height` goes as it is dragged `dx`, `dy` towards closing a viewer of `viewHeight`: it
 * follows the finger, held back upwards, and shrinks about its middle. A translation before a scale from its top left.
 */
export function dismissPlacement(dx: number, dy: number, width: number, height: number, viewHeight: number) {
  const progress = dismissProgress(dy, viewHeight)
  const scale = 1 - progress * DISMISS_SHRINK
  return {
    x: dx + ((1 - scale) * width) / 2,
    y: resist(dy, dy >= 0) + ((1 - scale) * height) / 2,
    scale,
    progress,
  }
}

/** What a swipe does once the finger lifts. */
export type SwipeOutcome = 'previous' | 'next' | 'close' | 'stay'

/**
 * What a swipe along `axis` that ended `dx`, `dy` from where it started at `speed` does in a viewer of `width` by
 * `height`: across to a neighbour that exists, down to close, anything else springs back.
 */
export function swipeOutcome({
  axis,
  dx,
  dy,
  speed,
  width,
  height,
  previous,
  next,
}: {
  axis: 'x' | 'y'
  dx: number
  dy: number
  speed: { x: number; y: number }
  width: number
  height: number
  previous: boolean
  next: boolean
}): SwipeOutcome {
  // A swipe counts once it went far enough or was flicked; a flick back against it keeps the photo.
  const passes = (distance: number, along: number, share: number, towards: number) =>
    towards > -FLICK_SPEED && (distance > along * share || (distance > FLICK_DISTANCE && towards > FLICK_SPEED))
  if (axis === 'y') return passes(dy, height, CLOSE_SHARE, speed.y) ? 'close' : 'stay'
  if (dx < 0 && next && passes(-dx, width, STEP_SHARE, -speed.x)) return 'next'
  if (dx > 0 && previous && passes(dx, width, STEP_SHARE, speed.x)) return 'previous'
  return 'stay'
}
