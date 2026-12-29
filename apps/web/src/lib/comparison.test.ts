import { describe, expect, it } from 'vitest'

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

describe('takeOut', () => {
  it('gives the focus to the next photo, and from the last one to the one before', () => {
    const start = focusOn(compare(five), five, 'b', 12)
    const without = take(start, 'b')
    expect(comparedOf(without, NONE)).toEqual(['a', 'c', 'd', 'e'])
    expect(focused(without)).toBe('c')
    expect(focused(take(focusOn(start, five, 'e', 12), 'e'))).toBe('d')
  })

  it('leaves the focus where it is when another photo goes', () => {
    expect(focused(take(focusOn(compare(five), five, 'd', 12), 'a'))).toBe('d')
  })

  it('leaves the last photo in, and ignores one that is not shown', () => {
    const last = take(compare(five), 'a', 'b', 'c', 'd')
    expect(take(last, 'e')).toBe(last)
    expect(take(last, 'a')).toBe(last)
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

describe('a photo that is gone from the library', () => {
  it('leaves its focus to the one in its place', () => {
    expect(focused(focusOn(compare(five), five, 'c', 12), new Set(['c']))).toBe('d')
    expect(focused(focusOn(compare(five), five, 'e', 12), new Set(['e']))).toBe('d')
  })

  it('leaves no focus when it was the last', () => {
    expect(focusIndex(compare(['a']), [])).toBe(-1)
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

describe('indexAfter', () => {
  it('moves in rows and columns and stays at the edges', () => {
    const from = (key: string, index: number) => indexAfter(key, index, 7, 3)
    expect(from('ArrowRight', 2)).toBe(3)
    expect(from('ArrowLeft', 0)).toBe(0)
    expect(from('ArrowDown', 1)).toBe(4)
    expect(from('ArrowUp', 4)).toBe(1)
    expect(from('ArrowUp', 1)).toBe(1)
    expect(from('ArrowRight', 6)).toBe(6)
    expect(from('ArrowDown', 6)).toBe(6)
    expect(from('Enter', 1)).toBeUndefined()
  })

  it('leads down to the end of a shorter last row', () => {
    expect(indexAfter('ArrowDown', 5, 7, 3)).toBe(6)
  })
})

describe('arrange', () => {
  const room = { width: 1600, height: 900 }
  const columns = (aspects: number[], where = room) => arrange(where, aspects, 4).columns

  it('puts upright photos beside each other and panoramas below each other', () => {
    expect(columns([0.67, 0.67])).toBe(2)
    expect(columns([4, 4])).toBe(1)
    expect(columns([0.67, 0.67], { width: 800, height: 1600 })).toBe(1)
  })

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

  it('has no negative sizes in a room that is not laid out yet', () => {
    expect(arrange({ width: 0, height: 0 }, [1, 1, 1], 4)).toMatchObject({ width: 0, height: 0 })
  })
})

describe('atFullSize', () => {
  const photos = five.map((id) => ({ id, pixels: { width: 10, height: 10 } }))

  it('prefers those that had the focus last, then the order', () => {
    expect([...atFullSize(photos, ['d', 'b'], 300)]).toEqual(['d', 'b', 'a'])
  })

  it('takes one photo however large it is', () => {
    expect([...atFullSize(photos, ['c'], 1)]).toEqual(['c'])
    expect(atFullSize([], []).size).toBe(0)
  })

  it('takes twelve photos of 24 megapixels, but not of 48', () => {
    const twelve = (width: number, height: number) =>
      Array.from({ length: 12 }, (_, index) => ({ id: String(index), pixels: { width, height } }))
    expect(atFullSize(twelve(6000, 4000), []).size).toBe(12)
    const large = atFullSize(twelve(8064, 6048), [])
    expect(large.size).toBeLessThan(12)
    expect(large.size * 8064 * 6048).toBeLessThanOrEqual(MOST_PIXELS)
  })
})
