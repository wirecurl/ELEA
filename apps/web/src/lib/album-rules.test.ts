import { describe, expect, it } from 'vitest'

import type { AlbumRule } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { draftOf, leavesOut, ruleOf, ruleOfSearch, timeError, type TimeDraft } from './album-rules'

const today = new Date(2026, 11, 23)
const empty = draftOf(undefined, undefined, today)
const time = (changes: Partial<TimeDraft>): TimeDraft => ({ ...empty.time, ...changes })

const full: AlbumRule = {
  version: 1,
  scope: 'shared',
  people: ['anna', 'ben'],
  peopleMatch: 'any',
  withoutPeople: ['cleo'],
  time: { type: 'last', count: 30, unit: 'days' },
  places: [1, 2],
  withoutPlaces: [3],
  kind: 'video',
  favourites: true,
  cameras: [{ make: null, model: 'X100' }],
  contributors: ['dora'],
  albums: ['trip'],
  unrated: false,
  keywords: [],
  keywordsMatch: 'any',
}

describe('the form of a rule', () => {
  it('gives back the rule it was filled with', () => {
    expect(ruleOf(draftOf(full, { people: [], places: [], albums: [] }, today))).toEqual(full)
    for (const time of [
      { type: 'year', year: 2024 },
      { type: 'dates', from: '2024-05-01', to: null },
    ] satisfies AlbumRule['time'][]) {
      expect(ruleOf(draftOf({ version: 1, scope: 'all', time }, undefined, today))?.time).toEqual(time)
    }
  })

  it('is of a newer version with a collection alone', () => {
    const rule: AlbumRule = { ...full, version: 2, collection: 'selfies' }
    expect(ruleOf(draftOf(rule, undefined, today))).toEqual(rule)
    expect(ruleOf({ ...draftOf(rule, undefined, today), collection: undefined })).toEqual(full)
    expect(ruleOf({ ...empty, collection: 'raw' })).toMatchObject({ version: 2, collection: 'raw' })
  })

  it('is of the third version with stars or keywords alone', () => {
    const rule: AlbumRule = { ...full, version: 3, collection: 'selfies', rating: 4, keywords: ['Zoo'] }
    expect(ruleOf(draftOf(rule, undefined, today))).toEqual(rule)
    expect(ruleOf({ ...draftOf(rule, undefined, today), rating: undefined, keywords: [] })).toMatchObject({
      version: 2,
    })
    expect(ruleOf({ ...empty, rating: 1 })).toMatchObject({ version: 3, rating: 1 })
    expect(ruleOf({ ...empty, keywords: ['Zoo'] })).toMatchObject({ version: 3, keywords: ['Zoo'] })
  })

  it('is of the newest version without stars or with all of several keywords', () => {
    expect(ruleOf({ ...empty, unrated: true })).toMatchObject({ version: 4, unrated: true })
    const keywords = ['Zoo', 'Strand']
    const all = ruleOf({ ...empty, keywords, keywordsMatch: 'all' })
    expect(all).toMatchObject({ version: 4, keywords, keywordsMatch: 'all' })
    expect(ruleOf(draftOf(all, undefined, today))).toEqual(all)
    expect(ruleOf({ ...empty, keywords, keywordsMatch: 'any' })).toMatchObject({ version: 3, keywordsMatch: 'any' })
  })

  it('reads all of one keyword as any, which more apps know', () => {
    expect(ruleOf({ ...empty, keywords: ['Zoo'], keywordsMatch: 'all' })).toMatchObject({
      version: 3,
      keywordsMatch: 'any',
    })
    expect(ruleOf({ ...empty, favourites: true, keywordsMatch: 'all' })).toMatchObject({ version: 1 })
  })

  it('drops what is gone and keeps the rest', () => {
    const rule = ruleOf(draftOf(full, { people: ['ben', 'cleo'], places: [2, 3], albums: ['trip'] }, today))
    expect(rule).toEqual({ ...full, people: ['anna'], withoutPeople: [], places: [1], withoutPlaces: [], albums: [] })
  })

  it('is no rule until a criterion is chosen, which one of the libraries is', () => {
    expect(ruleOf(empty)).toBeUndefined()
    expect(ruleOf({ ...empty, peopleMatch: 'any' })).toBeUndefined()
    expect(ruleOf({ ...empty, scope: 'personal' })?.scope).toBe('personal')
    expect(ruleOf({ ...empty, favourites: true })?.time).toBeNull()
    expect(ruleOf({ ...empty, time: time({ mode: 'year' }) })?.time).toEqual({ type: 'year', year: 2026 })
  })

  it('is no rule while the time is wrong, and says why', () => {
    const wrong: [Partial<TimeDraft>, string][] = [
      [{ mode: 'year', year: null }, m.smart_year_invalid({ first: 1800, last: 9998 })],
      [{ mode: 'year', year: 1799 }, m.smart_year_invalid({ first: 1800, last: 9998 })],
      [{ mode: 'year', year: 2024.5 }, m.smart_year_invalid({ first: 1800, last: 9998 })],
      [{ mode: 'dates' }, m.smart_dates_missing()],
      [{ mode: 'dates', from: '2024-05-02', to: '2024-05-01' }, m.smart_dates_order()],
      [{ mode: 'last', count: 0 }, m.smart_count_invalid({ max: 1000 })],
      [{ mode: 'last', count: 1001 }, m.smart_count_invalid({ max: 1000 })],
      [{ mode: 'last', count: null }, m.smart_count_invalid({ max: 1000 })],
    ]
    for (const [changes, message] of wrong) {
      expect(timeError(time(changes))).toBe(message)
      expect(ruleOf({ ...empty, favourites: true, time: time(changes) })).toBeUndefined()
    }
    expect(timeError(time({ mode: 'dates', from: '2024-05-01', to: '2024-05-01' }))).toBeUndefined()
  })
})

describe('the rule of a search', () => {
  it('takes over the filters and not the words', () => {
    expect(ruleOfSearch({ q: 'beach', people: ['anna'], place: 7, from: '2024-05-01' })).toEqual({
      version: 1,
      scope: 'all',
      kind: undefined,
      favourites: false,
      people: ['anna'],
      places: [7],
      keywords: [],
      keywordsMatch: 'any',
      time: { type: 'dates', from: '2024-05-01', to: undefined },
    })
  })

  it('takes over a collection', () => {
    expect(ruleOfSearch({ collection: 'screenshots' })).toMatchObject({ version: 2, collection: 'screenshots' })
  })

  it('takes over stars and keywords, of which a search wants all unless it says otherwise', () => {
    expect(ruleOfSearch({ rating: 4 })).toMatchObject({ version: 3, rating: 4 })
    expect(ruleOfSearch({ unrated: true })).toMatchObject({ version: 4, unrated: true })
    const keywords = ['Zoo', 'Strand']
    expect(ruleOfSearch({ keywords })).toMatchObject({ version: 4, keywords, keywordsMatch: 'all' })
    expect(ruleOfSearch({ keywords, keywordsMatch: 'any' })).toMatchObject({ version: 3, keywordsMatch: 'any' })
    expect(ruleOfSearch({ keywords: ['Zoo'] })).toMatchObject({ version: 3, keywordsMatch: 'any' })
  })

  it('is none without a filter, or over the archive, which no album shows', () => {
    expect(ruleOfSearch({ q: 'beach' })).toBeUndefined()
    expect(ruleOfSearch({ q: 'beach', scope: 'shared' })).toBeUndefined()
    expect(ruleOfSearch({ favourites: true, archived: true })).toBeUndefined()
  })
})

it('knows a rule that leaves something out', () => {
  expect(leavesOut({ version: 1, scope: 'all', favourites: true })).toBe(false)
  expect(leavesOut({ version: 1, scope: 'all', withoutPeople: ['anna'] })).toBe(true)
  expect(leavesOut({ version: 1, scope: 'all', withoutPlaces: [1] })).toBe(true)
})
