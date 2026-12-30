import { describe, expect, it } from 'vitest'

import type { Mask, PhotoEdit } from '@/lib/api/schema.gen'

import {
  edgeTowards,
  maskMap,
  middleOf,
  movedTo,
  newShape,
  onCircle,
  resizedTo,
  turnedBy,
  turnedTo,
  withEnd,
  withRadius,
} from './mask-shape'
import { areMasks, REACH } from './masks'
import { draftOf, mirror, straightenTo, tiltTo, turn, UNEDITED } from './photo-edit'

const SIZE = { width: 4000, height: 3000 }
const start = (edit: Partial<PhotoEdit> = {}) => draftOf({ ...UNEDITED, ...edit }, SIZE)

const gradient: Mask = { gradient: { from: [0.2, 0.1], to: [0.2, 0.5] }, adjustments: { exposure: 1 } }
const upright = { centre: [0.5, 0.4], radii: [0.2, 0.1], feather: 50 }
const circle: Mask = { circle: upright, inverted: true }
const strokes: Mask = { strokes: [{ radius: 0.1, softness: 0, points: [[0.5, 0.5]] }] }

const expectNear = (place: readonly number[] | undefined, expected: readonly number[]) =>
  expected.forEach((value, axis) => expect(place?.[axis]).toBeCloseTo(value, 6))

describe('a mask over the photo', () => {
  it('lies in the photo as its file is, in parts of the longer side', () => {
    const map = maskMap(start(), SIZE)
    expect(map.toFrame([0.5, 0.25])).toEqual({ x: 2000, y: 1000 })
    expect(map.scaleAt({ x: 5, y: 5 })).toBeCloseTo(4000)
    // Turned to the right, its upper left corner is at the top right.
    const turned = maskMap(turn(start(), 1), SIZE)
    const corner = turned.toFrame([0, 0])
    expectNear([corner.x, corner.y], [3000, 0])
    expectNear(turned.toPhoto({ x: 3000, y: 0 }), [0, 0])
  })

  it('is found again wherever it is seen, however the photo is turned and tilted', () => {
    const lying = straightenTo(mirror(turn(start(), 1)), SIZE, 7)
    const tilted = tiltTo(tiltTo(lying, SIZE, 'vertical', 40), SIZE, 'horizontal', -20)
    const map = maskMap(tilted, SIZE)
    for (const place of [
      [0.1, 0.1],
      [0.9, 0.2],
      [0.5, 0.7],
    ])
      expectNear(map.toPhoto(map.toFrame(place)), place)
  })

  it('goes no further away than one may lie', () => {
    expect(maskMap(start(), SIZE).toPhoto({ x: 1e6, y: -1e6 })).toEqual([REACH, -REACH])
  })
})

describe('a new mask', () => {
  it('is in the middle of what the crop leaves', () => {
    const draft = start({ crop: { left: 0.5, top: 0, width: 0.5, height: 0.5 } })
    const [line, round] = [newShape('gradient', draft, SIZE), newShape('circle', draft, SIZE)]
    expectNear(line.gradient?.from, [0.75, 0.05625])
    expectNear(line.gradient?.to, [0.75, 0.225])
    expectNear(round.circle?.centre, [0.75, 0.1875])
    // A quarter of 1500 pixels.
    expectNear(round.circle?.radii, [0.09375, 0.09375])
    expect(areMasks([line, round])).toBe(true)
  })

  it('runs downwards as the photo is seen', () => {
    const { gradient: made } = newShape('gradient', turn(start(), 1), SIZE)
    if (!made) throw new Error('no gradient')
    // Down in a photo turned to the right is to the right in its file.
    expect(made.to[0]).toBeGreaterThan(made.from[0])
    expect(made.to[1]).toBeCloseTo(made.from[1])
  })
})

describe('moving a mask', () => {
  it('takes all of its shape along and leaves the rest', () => {
    const moved = movedTo(gradient, [0.5, 0.5])
    expectNear(moved.gradient?.from, [0.5, 0.3])
    expectNear(moved.gradient?.to, [0.5, 0.7])
    expect(moved.adjustments).toEqual({ exposure: 1 })
    expect(movedTo(circle, [0.1, 0.2])).toEqual({ circle: { ...upright, centre: [0.1, 0.2] }, inverted: true })
    expect(middleOf(strokes)).toBeUndefined()
    expect(movedTo(strokes, [0, 0])).toBe(strokes)
  })

  it('keeps a gradient as long as it is at the end of where it may lie', () => {
    const moved = movedTo(gradient, [REACH, REACH])
    expectNear(moved.gradient?.from, [REACH, REACH - 0.4])
    expectNear(moved.gradient?.to, [REACH, REACH])
  })
})

describe('the ends of a gradient', () => {
  it('move on their own, but never onto each other', () => {
    expect(withEnd(gradient, 'to', [0.4, 0.4]).gradient).toEqual({ from: [0.2, 0.1], to: [0.4, 0.4] })
    expect(withEnd(gradient, 'from', [0.2, 0.5])).toBe(gradient)
    expect(withEnd(circle, 'from', [0, 0])).toBe(circle)
  })
})

describe('the edge of a circle', () => {
  const turned = { ...upright, angle: 90 }

  it('turns with it', () => {
    expectNear(onCircle(upright, 1, 0), [0.7, 0.4])
    expectNear(onCircle(turned, 1, 0), [0.5, 0.6])
    expectNear(edgeTowards(turned, [0.5, 3]), [0.5, 0.6])
    expectNear(edgeTowards(upright, upright.centre), [0.7, 0.4])
  })

  it('makes it wider or higher', () => {
    expectNear(withRadius(circle, 0, [0.9, 0.9]).circle?.radii, [0.4, 0.1])
    expectNear(withRadius(circle, 1, [0.9, 0.9]).circle?.radii, [0.2, 0.5])
    expectNear(withRadius({ circle: turned }, 0, [0.5, 0.7]).circle?.radii, [0.3, 0.1])
    // Never nothing, on whichever side of the middle.
    expect(withRadius(circle, 0, [0.5, 0.4]).circle?.radii[0]).toBe(0.005)
  })

  it('makes all of it larger or smaller in the same shape', () => {
    expectNear(resizedTo(circle, [0.9, 0.4]).circle?.radii, [0.4, 0.2])
    expectNear(resizedTo(circle, [0.5, 0.4]).circle?.radii, [0.01, 0.005])
    expectNear(resizedTo(circle, [-REACH, 0.4]).circle?.radii, [2, 1])
  })

  it('turns towards a place, within half a turn', () => {
    expect(turnedTo(circle, [0.9, 0.4]).circle?.angle).toBe(90)
    expect(turnedTo({ circle: turned }, [0.9, 0.4]).circle?.angle).toBe(90)
    expect(turnedBy({ circle: { ...upright, angle: 175 } }, 15).circle?.angle).toBe(-170)
    expect(turnedBy({ circle: { ...upright, angle: -175 } }, -15).circle?.angle).toBe(170)
  })

  it('is of no use to other masks', () => {
    expect([withRadius(gradient, 0, [0, 0]), resizedTo(gradient, [0, 0]), turnedTo(gradient, [0, 0])]).toEqual([
      gradient,
      gradient,
      gradient,
    ])
  })
})
