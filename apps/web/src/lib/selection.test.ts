import { describe, expect, it } from 'vitest'

import { EMPTY_SELECTION, extend, keepShown, toggle, toggleAll } from './selection'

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

  it('replaces the last range from the same anchor, so moving back shrinks it', () => {
    const start = toggle(toggle(EMPTY_SELECTION, 'e'), 'b')
    const longer = extend(start, 'd', order)
    expect(ids(longer)).toEqual(['b', 'c', 'd', 'e'])
    const shorter = extend(longer, 'c', order)
    expect(ids(shorter)).toEqual(['b', 'c', 'e'])
    const across = extend(shorter, 'a', order)
    expect(ids(across)).toEqual(['a', 'b', 'e'])
    expect(across.anchor).toBe('b')

    const fresh = extend(toggle(across, 'd'), 'e', order)
    expect(ids(fresh)).toEqual(['a', 'b', 'd', 'e'])
  })

  it('starts a range at the given asset when there is no anchor', () => {
    const range = extend(EMPTY_SELECTION, 'd', order, 'b')
    expect(ids(range)).toEqual(['b', 'c', 'd'])
    expect(range.anchor).toBe('b')
    expect(ids(extend(range, 'c', order, 'd'))).toEqual(['b', 'c'])
  })

  it('picks a whole group, or puts it back when all of it is picked', () => {
    const some = toggle(EMPTY_SELECTION, 'b')
    const all = toggleAll(some, ['a', 'b', 'c'])
    expect(ids(all)).toEqual(['a', 'b', 'c'])
    expect(all.anchor).toBe('b')
    expect(ids(toggleAll(toggle(all, 'e'), ['a', 'b', 'c']))).toEqual(['e'])
    expect(ids(toggleAll(EMPTY_SELECTION, []))).toEqual([])
  })

  it('drops assets the grid no longer shows', () => {
    const picked = extend(toggle(EMPTY_SELECTION, 'a'), 'c', order)
    expect(keepShown(picked, () => true)).toBe(picked)

    const kept = keepShown(picked, (id) => id !== 'a')
    expect(ids(kept)).toEqual(['b', 'c'])
    expect(kept.anchor).toBeUndefined()
    expect([...(kept.range ?? [])].sort()).toEqual(['b', 'c'])
  })
})
