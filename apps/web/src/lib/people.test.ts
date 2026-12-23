import { describe, expect, it } from 'vitest'

import { m } from '@/paraglide/messages'
import { person } from '@/test/people'

import { groupPeople, isSameName, namedIn, personName } from './people'

describe('people', () => {
  it('takes names for the same whatever their case, accents and spaces around them', () => {
    expect(isSameName('Zoë', ' zoe ')).toBe(true)
    expect(isSameName('Anna', 'Anna B.')).toBe(false)
  })

  it('calls people without a name so', () => {
    expect(personName({ name: 'Anna' })).toBe('Anna')
    expect(personName({ name: null })).toBe(m.person_unnamed())
  })

  it('offers those of one library with a name by name, hidden ones too', () => {
    const elsewhere = person(4, 'Dora', { libraryId: 'other' })
    const people = [
      person(1, 'Zoe'),
      person(2, null),
      person(3, 'Émile', { hidden: true }),
      elsewhere,
      person(5, 'Finn'),
    ]
    expect(namedIn(people, person(1, '').libraryId, person(5, '').id).map(personName)).toEqual(['Émile', 'Zoe'])
  })

  it('puts hidden people in a group of their own, named or not', () => {
    const [anna, waiter, somebody, crowd] = [
      person(1, 'Anna'),
      person(2, 'Waiter', { hidden: true }),
      person(3, null),
      person(4, null, { hidden: true }),
    ]
    expect(groupPeople([anna, waiter, somebody, crowd])).toEqual({
      named: [anna],
      unnamed: [somebody],
      hidden: [waiter, crowd],
    })
  })
})
