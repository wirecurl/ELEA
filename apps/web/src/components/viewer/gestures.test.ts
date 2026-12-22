import { describe, expect, it } from 'vitest'

import {
  AXIS_SLOP,
  CLOSE_SHARE,
  DISMISS_SHRINK,
  dismissPlacement,
  dismissProgress,
  DOUBLE_TAP_MS,
  DOUBLE_TAP_SLOP,
  FLICK_DISTANCE,
  FLICK_SPEED,
  isDoubleTap,
  isTap,
  lockAxis,
  onVideoControls,
  resist,
  RESISTANCE,
  STEP_SHARE,
  swipeOutcome,
  TAP_MS,
  TAP_SLOP,
  velocity,
  VIDEO_CONTROLS,
} from './gestures'

const at = (x: number, y: number, time = 0) => ({ x, y, time })

describe('a tap', () => {
  it('is a short touch that stays in place', () => {
    expect(isTap(at(100, 100), at(103, 104, 120))).toBe(true)
  })

  it('is no tap once it moved as far as the slop', () => {
    expect(isTap(at(100, 100), at(100 + TAP_SLOP, 100, 50))).toBe(false)
  })

  it('is no tap when held too long', () => {
    expect(isTap(at(100, 100), at(100, 100, TAP_MS))).toBe(false)
  })
})

describe('a double tap', () => {
  it('is a second tap soon after the first and near it', () => {
    expect(isDoubleTap(at(100, 100, 0), at(110, 105, 200))).toBe(true)
  })

  it('is no double tap once too late or too far', () => {
    expect(isDoubleTap(at(100, 100, 0), at(100, 100, DOUBLE_TAP_MS))).toBe(false)
    expect(isDoubleTap(at(100, 100, 0), at(100 + DOUBLE_TAP_SLOP, 100, 100))).toBe(false)
  })
})

describe('the control bar of a video', () => {
  const video = { top: 100, height: 600 }

  it('is its foot', () => {
    expect(onVideoControls(700 - VIDEO_CONTROLS, video)).toBe(true)
    expect(onVideoControls(699, video)).toBe(true)
  })

  it('leaves the rest of it to swipes', () => {
    expect(onVideoControls(700 - VIDEO_CONTROLS - 1, video)).toBe(false)
    expect(onVideoControls(100, video)).toBe(false)
  })
})

describe('the direction of a drag', () => {
  it('is undecided until the drag has moved far enough', () => {
    expect(lockAxis(AXIS_SLOP - 1, 0)).toBeUndefined()
    expect(lockAxis(8, 7)).toBe('x')
  })

  it('follows the larger movement, across on a tie', () => {
    expect(lockAxis(-30, 10)).toBe('x')
    expect(lockAxis(5, 30)).toBe('y')
    expect(lockAxis(20, -20)).toBe('x')
  })
})

describe('the speed at the end of a drag', () => {
  it('is measured over its last moments only', () => {
    expect(velocity([at(0, 0, 0), at(10, 0, 400), at(60, 20, 450), at(110, 40, 500)])).toEqual({ x: 1, y: 0.4 })
  })

  it('is nothing for a drag without time', () => {
    expect(velocity([])).toEqual({ x: 0, y: 0 })
    expect(velocity([at(0, 0, 100)])).toEqual({ x: 0, y: 0 })
    expect(velocity([at(0, 0, 100), at(50, 0, 100)])).toEqual({ x: 0, y: 0 })
  })
})

describe('a drag towards a side', () => {
  it('moves the photo all the way where there is a neighbour, and held back where there is none', () => {
    expect(resist(-200, true)).toBe(-200)
    expect(resist(-200, false)).toBe(-200 * RESISTANCE)
  })
})

describe('a drag down to close', () => {
  it('goes from nothing to all of it over half the height', () => {
    expect(dismissProgress(-50, 800)).toBe(0)
    expect(dismissProgress(200, 800)).toBe(0.5)
    expect(dismissProgress(600, 800)).toBe(1)
    expect(dismissProgress(100, 0)).toBe(0)
  })

  it('moves the photo with the finger and shrinks it about its middle', () => {
    const placed = dismissPlacement(40, 400, 1000, 600, 800)
    expect(placed.progress).toBe(1)
    expect(placed.scale).toBe(1 - DISMISS_SHRINK)
    expect(placed.x).toBeCloseTo(40 + 150)
    expect(placed.y).toBeCloseTo(400 + 90)
  })

  it('holds the photo back upwards', () => {
    expect(dismissPlacement(0, -100, 1000, 600, 800)).toEqual({ x: 0, y: -100 * RESISTANCE, scale: 1, progress: 0 })
  })
})

describe('what a swipe does', () => {
  const view = { width: 1000, height: 800, previous: true, next: true, speed: { x: 0, y: 0 } }

  it('moves on once it went far enough across', () => {
    const far = STEP_SHARE * 1000 + 1
    expect(swipeOutcome({ ...view, axis: 'x', dx: -far, dy: 0 })).toBe('next')
    expect(swipeOutcome({ ...view, axis: 'x', dx: far, dy: 0 })).toBe('previous')
    expect(swipeOutcome({ ...view, axis: 'x', dx: -far + 2, dy: 0 })).toBe('stay')
  })

  it('moves on with a short flick', () => {
    const flick = { x: -(FLICK_SPEED + 0.1), y: 0 }
    expect(swipeOutcome({ ...view, axis: 'x', dx: -(FLICK_DISTANCE + 1), dy: 0, speed: flick })).toBe('next')
    expect(swipeOutcome({ ...view, axis: 'x', dx: -(FLICK_DISTANCE - 1), dy: 0, speed: flick })).toBe('stay')
  })

  it('stays when flicked back against the swipe', () => {
    expect(swipeOutcome({ ...view, axis: 'x', dx: -600, dy: 0, speed: { x: FLICK_SPEED + 0.1, y: 0 } })).toBe('stay')
  })

  it('stays at an end', () => {
    expect(swipeOutcome({ ...view, axis: 'x', dx: -600, dy: 0, next: false })).toBe('stay')
    expect(swipeOutcome({ ...view, axis: 'x', dx: 600, dy: 0, previous: false })).toBe('stay')
  })

  it('closes once it went far enough down or was flicked down', () => {
    expect(swipeOutcome({ ...view, axis: 'y', dx: 0, dy: CLOSE_SHARE * 800 + 1 })).toBe('close')
    expect(swipeOutcome({ ...view, axis: 'y', dx: 0, dy: 40, speed: { x: 0, y: 1 } })).toBe('close')
    expect(swipeOutcome({ ...view, axis: 'y', dx: 0, dy: 40 })).toBe('stay')
  })

  it('does not close upwards or when flicked back up', () => {
    expect(swipeOutcome({ ...view, axis: 'y', dx: 0, dy: -400, speed: { x: 0, y: -1 } })).toBe('stay')
    expect(swipeOutcome({ ...view, axis: 'y', dx: 0, dy: 300, speed: { x: 0, y: -1 } })).toBe('stay')
  })
})
