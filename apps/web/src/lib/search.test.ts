import { describe, expect, it } from 'vitest'

import { searchBody, timelineOfSearch, validateSearchOf } from './search'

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
      from: '2024-13-01',
      to: '2024-02-30x',
      extra: 'kept by nobody',
    })
    expect(Object.keys(dropped).sort()).toEqual(
      ['archived', 'favourites', 'from', 'kind', 'place', 'q', 'scope', 'to'].sort(),
    )
    expect(Object.values(dropped).every((value) => value === undefined)).toBe(true)
  })

  it('takes only the place ids the server has', () => {
    expect(validateSearchOf({ place: -1 }).place).toBeUndefined()
    expect(validateSearchOf({ place: 2 ** 32 }).place).toBeUndefined()
    expect(validateSearchOf({ place: 2 ** 32 - 1 }).place).toBe(2 ** 32 - 1)
    expect(validateSearchOf({ place: 0 }).place).toBe(0)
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
  })
})
