import { describe, expect, it } from 'vitest'

import type { FacePlace } from '@/lib/api/schema.gen'

import { frameAt, frameBetween, frameInMiddle, growFrame, moveFrame, resizeFrame } from './face-frame'

const photo = { left: 100, top: 50, width: 1000, height: 500 }

const near = (place: FacePlace, left: number, top: number, width: number, height: number) => {
  expect(place.left).toBeCloseTo(left)
  expect(place.top).toBeCloseTo(top)
  expect(place.width).toBeCloseTo(width)
  expect(place.height).toBeCloseTo(height)
}
const onThePhoto = ({ left, top, width, height }: FacePlace) =>
  left >= 0 && top >= 0 && left + width <= 1 && top + height <= 1 && width >= 0.005 && height >= 0.005

describe('a frame around a face', () => {
  it('goes around the point tapped, and stays on the photo at its edge and beside it', () => {
    near(frameAt({ x: 600, y: 300 }, photo), 0.456, 0.39, 0.088, 0.22)
    for (const point of [
      { x: 100, y: 50 },
      { x: 1100, y: 550 },
      { x: -500, y: 9000 },
    ])
      expect(onThePhoto(frameAt(point, photo))).toBe(true)
  })

  it('is no larger than a third of a small photo', () => {
    const place = frameAt({ x: 30, y: 30 }, { left: 0, top: 0, width: 60, height: 60 })
    expect(Math.max(place.width, place.height)).toBeLessThanOrEqual(1 / 3 + 1e-9)
  })

  it('goes to the middle of what is seen of a zoomed photo', () => {
    const place = frameInMiddle(
      { left: -3000, top: 0, width: 4000, height: 2000 },
      { left: 0, top: 0, width: 800, height: 600 },
    )
    expect(place.left + place.width / 2).toBeCloseTo(3400 / 4000)
    expect(place.top + place.height / 2).toBeCloseTo(300 / 2000)
  })

  it('is drawn from any corner to the one across, and cut at the edge of the photo', () => {
    near(frameBetween({ x: 300, y: 250 }, { x: 200, y: 150 }, photo), 0.1, 0.2, 0.1, 0.2)
    near(frameBetween({ x: 1000, y: 500 }, { x: 5000, y: 5000 }, photo), 0.9, 0.9, 0.1, 0.1)
  })

  it('is never smaller than can be seen, however little was drawn', () => {
    const place = frameBetween({ x: 1100, y: 550 }, { x: 1100, y: 550 }, photo)
    expect(place.width * photo.width).toBeGreaterThanOrEqual(16)
    expect(place.height * photo.height).toBeGreaterThanOrEqual(16)
    expect(onThePhoto(place)).toBe(true)
  })

  const place = { left: 0.4, top: 0.4, width: 0.1, height: 0.2 }

  it('moves without changing its size, up to the edge', () => {
    near(moveFrame(place, 100, -50, photo), 0.5, 0.3, 0.1, 0.2)
    near(moveFrame(place, 9000, 9000, photo), 0.9, 0.8, 0.1, 0.2)
  })

  it('changes its size at a corner while the opposite one stays', () => {
    near(resizeFrame(place, { x: 'left', y: 'top' }, -100, -50, photo), 0.3, 0.3, 0.2, 0.3)
    near(resizeFrame(place, { x: 'right', y: 'bottom' }, 100, 50, photo), 0.4, 0.4, 0.2, 0.3)
    // Dragged past the opposite corner it stops at its smallest.
    near(resizeFrame(place, { x: 'left', y: 'bottom' }, 900, -900, photo), 0.484, 0.4, 0.016, 0.032)
    expect(onThePhoto(resizeFrame(place, { x: 'right', y: 'top' }, 9000, -9000, photo))).toBe(true)
  })

  it('grows and shrinks around its middle', () => {
    near(growFrame(place, 100, 0, photo), 0.35, 0.4, 0.2, 0.2)
    expect(onThePhoto(growFrame(place, -9000, 9000, photo))).toBe(true)
  })
})
