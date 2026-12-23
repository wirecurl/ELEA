import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { type DrawnEdit, drawnEdits, holdDrawnEdit, inDrawnShape, MOST_DRAWN, releaseDrawnEdits } from './drawn-edits'
import { UNEDITED } from './photo-edit'

const drawn = (url: string, aspect = 1): DrawnEdit => ({ edit: UNEDITED, url, image: new Image(), aspect })

beforeEach(() => void vi.spyOn(URL, 'revokeObjectURL').mockReturnValue(undefined))
afterEach(() => {
  releaseDrawnEdits(drawnEdits())
  vi.restoreAllMocks()
})

describe('the edits drawn here', () => {
  it('keep to a screenful, the oldest going first with their memory', () => {
    for (let index = 0; index < MOST_DRAWN; index++) holdDrawnEdit(`${index}`, drawn(`blob:${index}`))
    // Drawn again, so no longer the oldest.
    holdDrawnEdit('0', drawn('blob:again'))
    expect(URL.revokeObjectURL).toHaveBeenCalledExactlyOnceWith('blob:0')

    holdDrawnEdit('one more', drawn('blob:more'))

    expect(drawnEdits().size).toBe(MOST_DRAWN)
    expect(drawnEdits().has('1')).toBe(false)
    expect(drawnEdits().get('0')?.url).toBe('blob:again')
    expect(URL.revokeObjectURL).toHaveBeenLastCalledWith('blob:1')
  })

  it('are let go of only by who means the same one', () => {
    const first = drawn('blob:first')
    const second = drawn('blob:second')
    holdDrawnEdit('a', first)
    holdDrawnEdit('a', second)

    releaseDrawnEdits([['a', first]])
    expect(drawnEdits().get('a')).toBe(second)
    releaseDrawnEdits([['a', second]])
    expect(drawnEdits().size).toBe(0)
    expect(URL.revokeObjectURL).toHaveBeenLastCalledWith('blob:second')
  })

  it('give assets their shape, and leave lists without them alone', () => {
    const assets = [
      { id: 'a', aspectRatio: 1.5 },
      { id: 'b', aspectRatio: 1.5 },
    ]
    expect(inDrawnShape(assets, drawnEdits())).toBe(assets)

    holdDrawnEdit('b', drawn('blob:b', 0.8))

    expect(inDrawnShape(assets, drawnEdits())).toEqual([
      { id: 'a', aspectRatio: 1.5 },
      { id: 'b', aspectRatio: 0.8 },
    ])
  })
})
