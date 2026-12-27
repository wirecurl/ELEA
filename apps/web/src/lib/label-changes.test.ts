import { describe, expect, it } from 'vitest'

import type { AssetLabels } from '@/lib/api/schema.gen'

import { areSame, changed, keywordShares, ratingShares, restoring } from './label-changes'

const labels = (assetId: string, rating: number | null, ...keywords: string[]): AssetLabels => ({
  assetId,
  rating,
  keywords,
})

describe('what assets have', () => {
  const assets = [labels('a', 3, 'Zoo', 'am See'), labels('b', null, 'ZOO'), labels('c', 3)]

  it('counts keywords however they are written, in their order', () => {
    expect(keywordShares(assets)).toEqual([
      { name: 'am See', count: 1 },
      { name: 'Zoo', count: 2 },
    ])
    expect(keywordShares([])).toEqual([])
  })

  it('counts stars from the most to none', () => {
    expect(ratingShares([...assets, labels('d', 5)])).toEqual([
      { rating: 5, count: 1 },
      { rating: 3, count: 2 },
      { rating: null, count: 1 },
    ])
  })
})

describe('a change', () => {
  it('leaves what it does not name and keeps the spelling there is', () => {
    const before = labels('a', 3, 'Zoo', 'Käse')
    expect(changed(before, { add: ['ZOO', 'Boot'], remove: ['KÄSE'] })).toEqual(labels('a', 3, 'Zoo', 'Boot'))
    expect(changed(before, { rating: null, add: [], remove: [] })).toEqual({ ...before, rating: null })
  })

  it('compares keywords in any order and spelling', () => {
    expect(areSame(labels('a', 1, 'x', 'Y'), labels('a', 1, 'y', 'X'))).toBe(true)
    expect(areSame(labels('a', 1, 'x'), labels('a', 1, 'x', 'y'))).toBe(false)
    expect(areSame(labels('a', 1, 'x', 'y'), labels('a', 1, 'x', 'z'))).toBe(false)
    expect(areSame(labels('a', 1), labels('a', null))).toBe(false)
  })
})

describe('taking a change back', () => {
  const change = { rating: 5, add: ['Zoo'], remove: ['See'] }
  const before = [labels('a', 3, 'See'), labels('b', null, 'zoo'), labels('c', 3, 'SEE'), labels('d', null)]
  const made = before.map((asset) => ({ before: asset, after: changed(asset, change) }))
  const after = made.map((one) => one.after)

  it('gives each what it had, those that are the same together', () => {
    const { changes, restored, kept } = restoring(made, after)
    expect(changes).toEqual([
      { ids: ['a', 'c'], change: { rating: 3, add: [], remove: [] } },
      { ids: ['a'], change: { add: ['See'], remove: [] } },
      { ids: ['a', 'c', 'd'], change: { add: [], remove: ['Zoo'] } },
      { ids: ['b', 'd'], change: { rating: null, add: [], remove: [] } },
      { ids: ['c'], change: { add: ['SEE'], remove: [] } },
    ])
    expect([...restored]).toEqual(['a', 'b', 'c', 'd'])
    expect(kept).toEqual([])
    for (const asset of before) {
      const back = changes
        .filter(({ ids }) => ids.includes(asset.assetId))
        .reduce((labels, step) => changed(labels, step.change), changed(asset, change))
      expect(areSame(back, asset)).toBe(true)
    }
  })

  it('leaves alone what somebody changed since and what is gone', () => {
    const now = [labels('a', 4, 'Zoo'), labels('b', 5, 'zoo', 'Boot'), ...after.slice(2, 3)]
    const { changes, restored, kept } = restoring(made, now)
    expect([...restored]).toEqual(['c'])
    expect(kept).toEqual(['a', 'b', 'd'])
    expect(new Set(changes.flatMap(({ ids }) => ids))).toEqual(new Set(['c']))
  })
})
