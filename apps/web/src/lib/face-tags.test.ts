import { describe, expect, it } from 'vitest'

import {
  type Box,
  inReadingOrder,
  isCutAway,
  onPhoto,
  placeTags,
  shared,
  tagBeside,
  type Tagged,
  within,
} from './face-tags'

const box = (left: number, top: number, width: number, height: number): Box => ({ left, top, width, height })
const bounds = box(0, 0, 1000, 800)
const tag = { width: 80, height: 24 }
const tagged = (id: string, frame: Box, extra: Partial<Tagged> = {}): Tagged => ({ id, frame, tag, rank: 0, ...extra })
const inside = (inner: Box, outer: Box) =>
  inner.left >= outer.left &&
  inner.top >= outer.top &&
  inner.left + inner.width <= outer.left + outer.width &&
  inner.top + inner.height <= outer.top + outer.height

describe('boxes', () => {
  it('share the area both cover, and nothing where they only touch', () => {
    expect(shared(box(0, 0, 10, 10), box(5, 6, 10, 10))).toBe(20)
    expect(shared(box(0, 0, 10, 10), box(10, 0, 10, 10))).toBe(0)
  })

  it('are cut to the bounds, or gone outside of them', () => {
    expect(within(box(-5, 5, 10, 10), bounds)).toEqual(box(0, 5, 5, 10))
    expect(within(box(-20, 5, 10, 10), bounds)).toBeUndefined()
  })

  it('are placed on the photo as it is shown', () => {
    expect(onPhoto(box(0.5, 0.25, 0.1, 0.2), box(-100, 50, 2000, 1000))).toEqual(box(900, 300, 200, 200))
  })

  it('are cut away where nothing of them is left', () => {
    expect(isCutAway(box(1, 0.2, 0, 0.1))).toBe(true)
    expect(isCutAway(box(0.2, 0, 0.1, 0))).toBe(true)
    expect(isCutAway(box(0.99, 0.2, 0.01, 0.1))).toBe(false)
  })

  it('read from left to right, and from the top where they are above one another', () => {
    expect(inReadingOrder([box(5, 9, 1, 1), box(5, 2, 1, 1), box(1, 7, 1, 1)]).map(({ top }) => top)).toEqual([7, 2, 9])
  })
})

describe('tags', () => {
  it('go under their face, centred', () => {
    expect(placeTags([tagged('a', box(400, 300, 100, 120))], bounds).get('a')).toEqual(box(410, 426, 80, 24))
  })

  it('go over a face at the foot, and stay in the picture at its sides', () => {
    const over = placeTags([tagged('a', box(400, 680, 100, 120))], bounds).get('a')
    expect(over).toEqual(box(410, 650, 80, 24))
    for (const frame of [box(-60, 300, 70, 90), box(980, 300, 70, 90), box(0, 0, 40, 50), box(960, 750, 60, 90)]) {
      const placed = placeTags([tagged('a', frame)], bounds).get('a')
      expect(placed && inside(placed, bounds)).toBe(true)
    }
  })

  it('stay within a face that fills the picture', () => {
    const placed = placeTags([tagged('a', box(-500, -500, 2000, 1800))], bounds).get('a')
    expect(placed && inside(placed, bounds)).toBe(true)
  })

  it('make way for another face and for one another', () => {
    // The place under the upper face is taken by the lower one.
    const faces = [tagged('a', box(400, 200, 100, 120)), tagged('b', box(395, 322, 110, 120))]
    const placed = placeTags(faces, bounds)
    const [a, b] = [placed.get('a'), placed.get('b')]
    expect(a && b && shared(a, b)).toBe(0)
    for (const face of faces)
      for (const [id, at] of placed) if (id !== face.id) expect(shared(at, face.frame)).toBeLessThan(80 * 24 * 0.12)
  })

  it('are left out where there is no room, the unnamed before the named', () => {
    const narrow = box(0, 0, 120, 60)
    const [left, right, wide] = [box(0, 0, 60, 30), box(60, 0, 60, 30), { width: 110, height: 24 }]
    const placed = placeTags(
      [tagged('unnamed', left, { tag: wide, rank: 2 }), tagged('named', right, { tag: wide })],
      narrow,
    )
    expect([...placed.keys()]).toEqual(['named'])
    expect(placeTags([tagged('a', left, { tag: { width: 121, height: 24 } })], narrow).size).toBe(0)
  })

  it('are not placed before they are measured', () => {
    expect(placeTags([tagged('a', box(400, 300, 100, 120), { tag: { width: 0, height: 0 } })], bounds).size).toBe(0)
  })

  it('never cover one another in a crowd, and name most of it', () => {
    const crowd = Array.from({ length: 40 }, (_, index) =>
      tagged(String(index), box((index % 8) * 120 + 10, Math.floor(index / 8) * 150 + 10, 70, 85)),
    )
    const placed = [...placeTags(crowd, bounds).values()]
    expect(placed.length).toBeGreaterThan(30)
    for (const [index, one] of placed.entries())
      for (const other of placed.slice(index + 1)) expect(shared(one, other)).toBe(0)
  })

  it('show beside a single face, over it at the foot', () => {
    expect(tagBeside(box(400, 300, 100, 120), tag, bounds)).toEqual(box(410, 426, 80, 24))
    expect(tagBeside(box(400, 700, 100, 100), tag, bounds)).toEqual(box(410, 670, 80, 24))
    expect(inside(tagBeside(box(-200, -200, 2000, 2000), tag, bounds), bounds)).toBe(true)
  })
})
