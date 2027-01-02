import { describe, expect, it } from 'vitest'

import { personId } from '@/test/people'

import { isFiltered, isNarrowed, searchBody, timelineOfSearch, validateSearchOf } from './search'

describe('validateSearchOf', () => {
  it('keeps a search the app made', () => {
    expect(
      validateSearchOf({
        q: 'Hund am Strand',
        scope: 'shared',
        kind: 'video',
        favourites: true,
        archived: true,
        place: 2_661_604,
        collection: 'selfies',
        people: [personId(1), personId(2)],
        from: '2024-01-01',
        to: '2024-12-31',
      }),
    ).toEqual({
      q: 'Hund am Strand',
      scope: 'shared',
      kind: 'video',
      favourites: true,
      archived: true,
      place: 2_661_604,
      collection: 'selfies',
      people: [personId(1), personId(2)],
      from: '2024-01-01',
      to: '2024-12-31',
    })
  })

  it('reads a number typed into the address as text', () => {
    expect(validateSearchOf({ q: 1984 }).q).toBe('1984')
  })

  it('drops what a request could not carry, leaving each key in place', () => {
    const dropped = validateSearchOf({
      q: '   ',
      scope: 'all',
      kind: 'gif',
      favourites: 'yes',
      archived: 1,
      place: 1.5,
      collection: 'pets',
      people: ['Anna'],
      rating: 6,
      unrated: 'yes',
      keywords: ['  ', 5],
      keywordsMatch: 'any',
      from: '2024-13-01',
      to: '2024-02-30x',
      extra: 'kept by nobody',
    })
    expect(Object.keys(dropped).sort()).toEqual(
      [
        'archived',
        'collection',
        'favourites',
        'from',
        'keywords',
        'keywordsMatch',
        'kind',
        'people',
        'place',
        'q',
        'rating',
        'scope',
        'to',
        'unrated',
      ].sort(),
    )
    expect(Object.values(dropped).every((value) => value === undefined)).toBe(true)
  })

  it('takes each person once and no more than the server does', () => {
    const many = Array.from({ length: 12 }, (_, index) => personId(index))
    expect(validateSearchOf({ people: [...many, personId(0)] }).people).toEqual(many.slice(0, 10))
    expect(validateSearchOf({ people: [personId(1), 5, personId(1)] }).people).toEqual([personId(1)])
    expect(validateSearchOf({ people: [] }).people).toBeUndefined()
    expect(validateSearchOf({ people: personId(1) }).people).toBeUndefined()
  })

  it('takes stars or their absence, never both', () => {
    expect(validateSearchOf({ rating: 5 })).toMatchObject({ rating: 5, unrated: undefined })
    expect(validateSearchOf({ rating: 3, unrated: true })).toMatchObject({ rating: undefined, unrated: true })
    for (const rating of [0, 2.5, '3']) expect(validateSearchOf({ rating }).rating).toBeUndefined()
  })

  it('takes each keyword once, however it is written, and any of them only where there are several', () => {
    expect(validateSearchOf({ keywords: [' Zoo ', 'zoo', 'Strand'], keywordsMatch: 'any' })).toMatchObject({
      keywords: ['Zoo', 'Strand'],
      keywordsMatch: 'any',
    })
    expect(validateSearchOf({ keywords: ['Zoo', 'ZOO'], keywordsMatch: 'any' }).keywordsMatch).toBeUndefined()
    expect(validateSearchOf({ keywords: ['Zoo', 'Strand'], keywordsMatch: 'all' }).keywordsMatch).toBeUndefined()
    const many = Array.from({ length: 12 }, (_, index) => `word ${index}`)
    expect(validateSearchOf({ keywords: many }).keywords).toEqual(many.slice(0, 10))
  })

  it('takes only the place ids the server has', () => {
    expect(validateSearchOf({ place: -1 }).place).toBeUndefined()
    expect(validateSearchOf({ place: 2 ** 32 }).place).toBeUndefined()
    expect(validateSearchOf({ place: 2 ** 32 - 1 }).place).toBe(2 ** 32 - 1)
    expect(validateSearchOf({ place: 0 }).place).toBe(0)
  })
})

describe('isNarrowed', () => {
  it('counts every filter but the libraries and the archive', () => {
    expect(isNarrowed(validateSearchOf({ q: 'beach', scope: 'shared', archived: true }))).toBe(false)
    expect(isNarrowed(validateSearchOf({ unrated: true }))).toBe(true)
    expect(isNarrowed(validateSearchOf({ keywords: ['Zoo'] }))).toBe(true)
    expect(isNarrowed(validateSearchOf({ to: '2024-05-01' }))).toBe(true)
  })
})

describe('isFiltered', () => {
  it('counts every filter, but not the text', () => {
    expect(isFiltered(validateSearchOf({ q: 'beach' }))).toBe(false)
    for (const filter of [{ archived: true }, { scope: 'shared' }, { kind: 'video' }, { unrated: true }]) {
      expect(isFiltered(validateSearchOf({ q: 'beach', ...filter }))).toBe(true)
    }
  })
})

describe('searchBody', () => {
  it('sends both libraries and no filters for a bare search, trimmed', () => {
    expect(searchBody({ q: '  sunset ' }, 0, 100)).toEqual({
      text: 'sunset',
      scope: 'all',
      kind: undefined,
      favourites: false,
      archived: false,
      place: undefined,
      from: undefined,
      to: undefined,
      offset: 0,
      limit: 100,
    })
  })
})

describe('timelineOfSearch', () => {
  it('names the view whose stacks the results stand for', () => {
    expect(timelineOfSearch({ q: 'x' })).toEqual({ view: 'library', scope: 'all', place: undefined })
    expect(timelineOfSearch({ q: 'x', favourites: true, scope: 'personal' })).toEqual({
      view: 'favourites',
      scope: 'personal',
      place: undefined,
    })
    expect(timelineOfSearch({ q: 'x', favourites: true, archived: true, place: 7 })).toEqual({
      view: 'archive',
      scope: 'all',
      place: 7,
    })
    expect(timelineOfSearch({ q: 'x', people: [personId(1), personId(2)] }).person).toBe(personId(1))
  })
})
