import { describe, expect, it } from 'vitest'

import { easeOutQuart, easeOutQuint, morphFrames, SLIDE_GAP, slideStart, transitionFor, within } from './motion'

const screen = { x: 0, y: 0, width: 1280, height: 800 }
const photo = { x: 40, y: 0, width: 1200, height: 800 }
const tile = { x: 300, y: 200, width: 200, height: 200 }

describe('the way the viewer comes and goes', () => {
  it('goes through a tile wholly on screen', () => {
    expect(transitionFor(tile, photo, screen, false)).toBe('morph')
  })

  it('fades without a tile, with one off screen or partly hidden, or with one or a photo of no size', () => {
    expect(transitionFor(undefined, photo, screen, false)).toBe('fade')
    expect(transitionFor({ ...tile, y: 900 }, photo, screen, false)).toBe('fade')
    expect(transitionFor({ ...tile, y: 700 }, photo, screen, false)).toBe('fade')
    expect(transitionFor({ ...tile, width: 0 }, photo, screen, false)).toBe('fade')
    expect(transitionFor(tile, { ...photo, height: 0 }, screen, false)).toBe('fade')
  })

  it('does not move at all for those who asked for less motion', () => {
    expect(transitionFor(tile, photo, screen, true)).toBe('none')
    expect(transitionFor(undefined, photo, screen, true)).toBe('none')
  })

  it('counts a tile touching the edges as on screen', () => {
    expect(within({ x: 0, y: 600, width: 200, height: 200 }, screen)).toBe(true)
    expect(within({ x: -1, y: 600, width: 200, height: 200 }, screen)).toBe(false)
  })
})

describe('the easings', () => {
  it('start at 0, end at 1 and slow down towards the end', () => {
    for (const ease of [easeOutQuint, easeOutQuart]) {
      expect(ease(0)).toBe(0)
      expect(ease(1)).toBe(1)
      expect(ease(0.5)).toBeGreaterThan(0.9)
    }
  })
})

describe('the frames of a morph', () => {
  const parse = (transform: unknown) => (typeof transform === 'string' ? transform.match(/-?[\d.]+/g)?.map(Number) : [])

  it('start on the box it comes from and end on the photo itself', () => {
    const frames = morphFrames(tile, photo, photo, easeOutQuint, 10)
    expect(frames.frame).toHaveLength(11)
    expect(parse(frames.frame[0]?.transform)).toEqual([260, 200, 200 / 1200, 200 / 800])
    expect(frames.frame.at(-1)?.transform).toBe('translate(0px, 0px) scale(1, 1)')
    expect(frames.photo.at(-1)?.transform).toBe('scale(1, 1)')
  })

  it('keep the photo in proportion, filling the box as a tile crops it', () => {
    const frames = morphFrames(tile, photo, photo, easeOutQuint, 10)
    frames.frame.forEach((frame, index) => {
      const [, , frameX = 0, frameY = 0] = parse(frame.transform) ?? []
      const [photoX = 0, photoY = 0] = parse(frames.photo[index]?.transform) ?? []
      const cover = frameX * photoX
      expect(cover).toBeCloseTo(frameY * photoY)
      expect(cover).toBeGreaterThanOrEqual(Math.max(frameX, frameY) - 1e-9)
    })
  })

  it('follow the easing between the boxes', () => {
    const frames = morphFrames(tile, photo, photo, () => 0.5, 2)
    expect(parse(frames.frame[1]?.transform)?.slice(0, 2)).toEqual([(300 + 40) / 2 - 40, 100])
  })
})

describe('sliding to a neighbour', () => {
  it('starts where the photo before it was, beside the new one', () => {
    expect(slideStart('next', 0, 1000)).toBe(1000 + SLIDE_GAP)
    expect(slideStart('previous', 0, 1000)).toBe(-1000 - SLIDE_GAP)
  })

  it('carries on from where a swipe or a slide left it', () => {
    expect(slideStart('next', -400, 1000)).toBe(600 + SLIDE_GAP)
    expect(slideStart('previous', 300, 1000)).toBe(-700 - SLIDE_GAP)
  })
})
