import { describe, expect, it } from 'vitest'

import cases from '../../../../crates/protocol/comparison-cases.json'
import {
  arrange,
  atFullSize,
  bringBack,
  compare,
  type Comparison,
  comparedOf,
  firstOnScreen,
  focusIndex,
  focusOn,
  indexAfter,
  MOST_COMPARED,
  MOST_PIXELS,
  takeOut,
  turnTo,
} from './comparison'
import { clamp, FIT, type Frame, pan, placement, type View, zoomAt } from './zoom'

const NONE: ReadonlySet<string> = new Set()
const five = ['a', 'b', 'c', 'd', 'e']
const focused = (comparison: Comparison, gone = NONE) => {
  const shown = comparedOf(comparison, gone)
  return shown[focusIndex(comparison, shown)]
}
const take = (comparison: Comparison, ...ids: string[]) =>
  ids.reduce((current, id) => takeOut(current, comparedOf(current, NONE), id), comparison)

describe('compare', () => {
  it('begins at the photo asked for, which is on screen, or else at the first', () => {
    expect(focused(compare(five))).toBe('a')
    const from = compare(five, 'e')
    expect(focused(from)).toBe('e')
    expect(firstOnScreen(from, 5, 2)).toBe(3)
    expect(firstOnScreen(from, 5, 12)).toBe(0)
    expect(focused(compare(five, 'elsewhere'))).toBe('a')
  })
})

/** What the clients agree on, as all of them are tested. */
describe('the shared cases', () => {
  it.each(cases.arrangements)('arrange $name', ({ room: [width = 0, height = 0], aspects, gap, result }) => {
    expect(arrange({ width, height }, aspects, gap)).toEqual(result)
  })

  const frameOf = ([width = 0, height = 0, aspect = 0]: number[]): Frame => ({ width, height, aspect })
  it.each(cases.views)('show the same spot: $name', ({ pane, steps, view, places }) => {
    const frame = frameOf(pane)
    const end = steps.reduce<View>((current, [step, ...by]) => {
      const [a = 0, b = 0, c = 0] = by.map(Number)
      return step === 'pan' ? pan(current, frame, a, b) : zoomAt(current, frame, a, { x: b, y: c })
    }, FIT)
    const [scale = 0, x = 0, y = 0] = view
    expect(end.scale).toBeCloseTo(scale, 5)
    expect(end.x).toBeCloseTo(x, 5)
    expect(end.y).toBeCloseTo(y, 5)
    for (const { pane: other, place } of places) {
      const { left, top, width, height } = placement(clamp(end, frameOf(other)), frameOf(other))
      const found = [left, top, width, height]
      place.forEach((value, index) => expect(found[index]).toBeCloseTo(value, 2))
    }
  })

  it.each(cases.steps)('$name', ({ photos, steps, shown, out, focus }) => {
    const gone = new Set<string>()
    let comparison = compare(photos)
    for (const [step, id = ''] of steps) {
      const left = comparedOf(comparison, gone)
      if (step === 'gone') gone.add(id)
      else if (step === 'takeOut') comparison = takeOut(comparison, left, id)
      else if (step === 'bringBack') comparison = bringBack(comparison, gone, id, MOST_COMPARED)
      else comparison = focusOn(comparison, left, id, MOST_COMPARED)
    }
    const left = comparedOf(comparison, gone)
    expect(left).toEqual(shown)
    if (out) expect(comparison.out).toEqual(out)
    expect(left[focusIndex(comparison, left)] ?? null).toBe(focus)
  })

  it.each(cases.arrows)('$towards from $index of $count', ({ towards, index, count, columns, result }) => {
    const key = `Arrow${towards.charAt(0).toUpperCase()}${towards.slice(1)}`
    expect(indexAfter(key, index, count, columns)).toBe(result)
  })

  it.each(cases.fullSize)('give full size to $name', ({ pixels, recent, most, result }) => {
    const photos = pixels.map((width, index) => ({ id: String(index), pixels: { width, height: 1 } }))
    expect([...atFullSize(photos, recent.map(String), most)].toSorted()).toEqual(result.map(String))
  })
})

describe('bringBack', () => {
  it('puts a photo back in its place with the focus, and brings it on screen', () => {
    const back = bringBack(take(compare(five), 'b', 'e'), NONE, 'e', 2)
    expect(comparedOf(back, NONE)).toEqual(['a', 'c', 'd', 'e'])
    expect(back.out).toEqual(['b'])
    expect(focused(back)).toBe('e')
    expect(back.first).toBe(2)
  })

  it('does nothing when none was taken out', () => {
    const start = compare(five)
    expect(bringBack(start, NONE, undefined, 2)).toBe(start)
    expect(bringBack(start, NONE, 'a', 2)).toBe(start)
  })
})

describe('two photos on screen', () => {
  it('scrolls no further than the focus needs', () => {
    const start = focusOn(compare(five), five, 'b', 2)
    expect(start.first).toBe(0)
    const further = focusOn(start, five, 'c', 2)
    expect(further.first).toBe(1)
    expect(focusOn(further, five, 'b', 2).first).toBe(1)
    expect(focusOn(further, five, 'a', 2).first).toBe(0)
  })

  it('turns to the next two, and fills the screen at the end', () => {
    const next = turnTo(compare(five), five, 1, 2)
    expect([next.first, focused(next)]).toEqual([2, 'c'])
    const last = turnTo(next, five, 1, 2)
    expect([last.first, focused(last)]).toEqual([3, 'd'])
    expect(turnTo(last, five, 1, 2)).toBe(last)
    expect(turnTo(last, five, -1, 2).first).toBe(1)
  })

  it('stays filled when photos at the end go', () => {
    expect(firstOnScreen({ first: 3 }, 4, 2)).toBe(2)
    expect(firstOnScreen({ first: 3 }, 1, 2)).toBe(0)
  })
})

it('knows no other keys', () => {
  expect(indexAfter('Enter', 1, 7, 3)).toBeUndefined()
})

describe('arrange', () => {
  const room = { width: 1600, height: 900 }

  it('fills the room without going beyond it, whatever the shapes', () => {
    for (let count = 1; count <= MOST_COMPARED; count++) {
      for (const aspects of [
        Array.from({ length: count }, () => 1.5),
        Array.from({ length: count }, (_, i) => i + 0.2),
      ]) {
        const { columns: across, width, height } = arrange(room, aspects, 4)
        const rows = Math.ceil(count / across)
        expect(across * width + (across - 1) * 4).toBeLessThanOrEqual(room.width)
        expect(rows * height + (rows - 1) * 4).toBeLessThanOrEqual(room.height)
        expect(width * height).toBeGreaterThan(0)
      }
    }
  })
})

describe('atFullSize', () => {
  it('takes twelve photos of 24 megapixels, but not of 48', () => {
    const twelve = (width: number, height: number) =>
      Array.from({ length: 12 }, (_, index) => ({ id: String(index), pixels: { width, height } }))
    expect(atFullSize(twelve(6000, 4000), []).size).toBe(12)
    const large = atFullSize(twelve(8064, 6048), [])
    expect(large.size).toBeLessThan(12)
    expect(large.size * 8064 * 6048).toBeLessThanOrEqual(MOST_PIXELS)
  })
})
