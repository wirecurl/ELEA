import { describe, expect, it } from 'vitest'

import type { PhotoPerson } from './api/schema.gen'
import { cutOf, frameOf, letterOf, middleOfPerson, personAt } from './persons'
import { draftOf, UNEDITED } from './photo-edit'

const size = { width: 400, height: 200 }
const person: PhotoPerson = { map: '0a'.repeat(32), left: 0.25, top: 0.5, width: 0.25, height: 0.5 }

describe('the frame around a person', () => {
  it('is in the pixels of the photo, its parts each of their own side', () => {
    const { left, top, width, height } = frameOf(person, draftOf(UNEDITED, size), size)
    expect([left, top, width, height].map(Math.round)).toEqual([100, 100, 100, 100])
  })

  it('goes with the photo as it is turned and mirrored', () => {
    const turned = frameOf(person, draftOf({ ...UNEDITED, quarterTurns: 1 }, size), size)
    // What was at the bottom is on the left.
    expect([turned.left, turned.top, turned.width, turned.height].map(Math.round)).toEqual([0, 100, 100, 100])
    const mirrored = frameOf(person, draftOf({ ...UNEDITED, mirrored: true }, size), size)
    expect([mirrored.left, mirrored.top].map(Math.round)).toEqual([200, 100])
  })
})

describe('the cut-out of a person', () => {
  const shape = { width: 3, height: 4 }
  const frame = { left: 100, top: 50, width: 60, height: 200 }

  it('shows head and shoulders of somebody tall, with some air above', () => {
    expect(cutOf(frame, shape)).toEqual({ left: 100, top: 50 - 0.08 * 80, width: 60, height: 80 })
  })

  it('does not begin above the photo', () => {
    expect(cutOf({ ...frame, top: 2 }, shape)).toEqual({ left: 100, top: 0, width: 60, height: 80 })
  })

  it('shows all of whoever is no taller than it', () => {
    for (const height of [80, 60, 20]) expect(cutOf({ ...frame, height }, shape)).toEqual({ ...frame, height })
  })

  it('shows what is on top as the photo lies', () => {
    // Somebody who lies in the file with the head on its left, which only a turn to the right puts on top.
    const lying = { ...person, left: 0.125, top: 0.25, width: 0.5, height: 0.25 }
    const cut = (edit: object) => {
      const { left, top, width, height } = cutOf(frameOf(lying, draftOf({ ...UNEDITED, ...edit }, size), size), shape)
      return [left, top, width, height].map(Math.round)
    }
    expect(cut({}), 'all of them while they lie').toEqual([50, 50, 200, 50])
    expect(cut({ quarterTurns: 1 })).toEqual([100, 45, 50, 67])
    expect(cut({ quarterTurns: 1, mirrored: true }), 'mirrored before it is turned').toEqual([100, 145, 50, 67])
    expect(cut({ quarterTurns: 3 })).toEqual([50, 145, 50, 67])
  })
})

it('names persons with letters', () => {
  expect([0, 1, 9].map(letterOf)).toEqual(['A', 'B', 'J'])
})

/** Four cells across and two down. */
const map = (...cells: number[]) => ({ width: 4, height: 2, cells: Uint8Array.from(cells) })

describe('who is at a place', () => {
  const left = map(255, 130, 0, 0, 255, 100, 0, 0)
  const right = map(0, 125, 255, 0, 0, 155, 255, 0)

  it('is who has the larger share of it', () => {
    const at = (x: number, y: number) => personAt([left, right], [x, y])
    expect([at(0.1, 0.1), at(0.3, 0.1), at(0.3, 0.3), at(0.6, 0.3)]).toEqual([0, 0, 1, 1])
  })

  it('is nobody beside them, outside of the photo and before the maps are there', () => {
    expect(personAt([left, right], [0.9, 0.1])).toBe(-1)
    expect(
      [
        [-0.1, 0.1],
        [1, 0.1],
        [0.1, 0.5],
      ].map((place) => personAt([left, right], place)),
    ).toEqual([-1, -1, -1])
    expect(personAt([undefined, right], [0.1, 0.1])).toBe(-1)
    expect(personAt([], [0.1, 0.1])).toBe(-1)
  })
})

describe('the place of a letter', () => {
  it('is on the person, also where the middle of them is not', () => {
    expect(middleOfPerson(map(255, 255, 255, 0, 255, 255, 255, 0))).toEqual([0.375, 0.125])
    // Somebody before them hides the middle.
    const [x, y] = middleOfPerson(map(255, 0, 0, 255, 255, 0, 0, 255)) ?? []
    expect([0.125, 0.875]).toContain(x)
    expect([0.125, 0.375]).toContain(y)
  })

  it('is nowhere for nobody', () => {
    expect(middleOfPerson(map(0, 90, 0, 0, 0, 0, 0, 0))).toBeUndefined()
  })
})
