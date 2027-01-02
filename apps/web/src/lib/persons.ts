import { m } from '@/paraglide/messages'

import type { PhotoPerson } from './api/schema.gen'
import type { Subject } from './color/subject'
import { maskMap } from './mask-shape'
import { type Draft, type Rect, type Size, turnedSize } from './photo-edit'

/*
 * The persons the server told apart in a photo, to choose one of them for a mask. Places are in parts of the longer
 * side of the photo, as in masks.
 */

/** What somebody is called while one is chosen: a letter, as the masks have numbers, which follow another order. */
export const letterOf = (index: number): string => String.fromCharCode('A'.charCodeAt(0) + index)

/** From so much on, 0 to 255, a cell belongs to somebody. */
const THEIRS = 128

/** The frame around somebody where the photo is turned, straightened and tilted as in the draft, in its pixels. */
export function frameOf({ left, top, width, height }: PhotoPerson, draft: Draft, size: Size): Rect {
  const long = Math.max(size.width, size.height)
  const { toFrame } = maskMap(draft, size)
  const corners = [left, left + width].flatMap((x) =>
    [top, top + height].map((y) => toFrame([(x * size.width) / long, (y * size.height) / long])),
  )
  const [across, down] = [corners.map(({ x }) => x), corners.map(({ y }) => y)]
  const [first, highest] = [Math.min(...across), Math.min(...down)]
  return { left: first, top: highest, width: Math.max(...across) - first, height: Math.max(...down) - highest }
}

/** Persons with the frames around them, from left to right as the photo lies, which their letters follow. */
export const inOrder = <T extends PhotoPerson>(persons: readonly T[], draft: Draft, size: Size) =>
  persons
    .map((person) => ({ person, frame: frameOf(person, draft, size) }))
    .toSorted((a, b) => a.frame.left + a.frame.width / 2 - (b.frame.left + b.frame.width / 2))

/** Where somebody with this frame is in the photo as it is turned. */
export function placeOf({ left, width: wide }: Rect, draft: Draft, size: Size): string {
  const middle = (left + wide / 2) / turnedSize(size, draft.quarterTurns).width
  return middle < 1 / 3 ? m.edit_persons_left() : middle > 2 / 3 ? m.edit_persons_right() : m.edit_persons_middle()
}

/** How much of a cut-out of somebody tall is left free above them. */
const AIR = 0.08

/**
 * What a cut-out of this shape shows of somebody: all of them, or the upper part of somebody taller than that, where
 * their face is.
 */
export function cutOf(frame: Rect, shape: Size): Rect {
  const height = (frame.width * shape.height) / shape.width
  if (height >= frame.height) return frame
  return { ...frame, top: Math.max(frame.top - AIR * height, 0), height }
}

/** Which of these is at a place, -1 for nobody. */
export function personAt(maps: readonly (Subject | undefined)[], [x, y]: readonly number[]): number {
  const parts = maps.map((map) => {
    if (!map) return 0
    const long = Math.max(map.width, map.height)
    const [column, row] = [Math.floor(x * long), Math.floor(y * long)]
    return column < 0 || row < 0 || column >= map.width || row >= map.height ? 0 : map.cells[row * map.width + column]
  })
  const most = Math.max(...parts)
  return most < THEIRS ? -1 : parts.indexOf(most)
}

/** A place on somebody, as near to the middle of them as there is one: the middle itself may be hidden by somebody. */
export function middleOfPerson({ width, height, cells }: Subject): number[] | undefined {
  let [count, across, down] = [0, 0, 0]
  for (let cell = 0; cell < cells.length; cell += 1) {
    if (cells[cell] < THEIRS) continue
    count += 1
    across += cell % width
    down += Math.floor(cell / width)
  }
  if (count === 0) return undefined
  const [x, y] = [across / count, down / count]
  let [nearest, least] = [0, Infinity]
  for (let cell = 0; cell < cells.length; cell += 1) {
    if (cells[cell] < THEIRS) continue
    const off = ((cell % width) - x) ** 2 + (Math.floor(cell / width) - y) ** 2
    if (off < least) [nearest, least] = [cell, off]
  }
  const long = Math.max(width, height)
  return [((nearest % width) + 0.5) / long, (Math.floor(nearest / width) + 0.5) / long]
}
