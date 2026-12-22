import { describe, expect, it } from 'vitest'

import { EMPTY_SELECTION, extend, keepShown, toggle } from './selection'

const order = ['a', 'b', 'c', 'd', 'e']
const ids = (selection: { ids: ReadonlySet<string> }) => [...selection.ids].sort()

describe('selection', () => {
  it('picks and puts back single assets', () => {
    const picked = toggle(toggle(EMPTY_SELECTION, 'b'), 'd')
    expect(ids(picked)).toEqual(['b', 'd'])
    expect(picked.anchor).toBe('d')

    const back = toggle(picked, 'b')
    expect(ids(back)).toEqual(['d'])
    expect(back.anchor).toBe('b')
  })

  it('extends from the anchor in either direction and keeps what was picked', () => {
    const forward = extend(toggle(toggle(EMPTY_SELECTION, 'a'), 'b'), 'd', order)
    expect(ids(forward)).toEqual(['a', 'b', 'c', 'd'])
    expect(forward.anchor).toBe('b')

    expect(ids(extend(toggle(EMPTY_SELECTION, 'e'), 'c', order))).toEqual(['c', 'd', 'e'])
  })

  it('picks the asset alone without an anchor in the grid', () => {
    expect(ids(extend(EMPTY_SELECTION, 'c', order))).toEqual(['c'])
    expect(ids(extend(toggle(EMPTY_SELECTION, 'gone'), 'c', order))).toEqual(['c', 'gone'])
  })

  it('drops assets the grid no longer shows', () => {
    const picked = extend(toggle(EMPTY_SELECTION, 'a'), 'c', order)
    expect(keepShown(picked, () => true)).toBe(picked)

    const kept = keepShown(picked, (id) => id !== 'a')
    expect(ids(kept)).toEqual(['b', 'c'])
    expect(kept.anchor).toBeUndefined()
  })
})
