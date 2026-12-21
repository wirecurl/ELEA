import { describe, expect, it } from 'vitest'

import { m } from '@/paraglide/messages'

import { type AccountInput, validateAccount } from './account'

const valid: AccountInput = {
  username: 'anna',
  name: 'Anna Berg',
  password: 'correct horse',
  confirmation: 'correct horse',
}

const errorsFor = (change: Partial<AccountInput>) => {
  const result = validateAccount({ ...valid, ...change })
  return result.errors ?? {}
}

describe('validateAccount', () => {
  it('normalises a valid account into a request', () => {
    expect(validateAccount({ ...valid, username: '  Anna.Berg_2-x ', name: ' Anna Berg ' })).toEqual({
      request: { username: 'anna.berg_2-x', name: 'Anna Berg', password: 'correct horse' },
    })
  })

  it('keeps the password exactly as typed', () => {
    const password = '  spaces count  '
    expect(validateAccount({ ...valid, password, confirmation: password })).toMatchObject({ request: { password } })
  })

  it('checks the username', () => {
    expect(errorsFor({ username: '   ' }).username).toBe(m.account_username_missing())
    expect(errorsFor({ username: 'a'.repeat(64) }).username).toBeUndefined()
    expect(errorsFor({ username: 'a'.repeat(65) }).username).toBe(m.account_too_long({ max: '64' }))
    for (const username of ['anna berg', 'anna@home', 'änna', 'anna/..']) {
      expect(errorsFor({ username }).username, username).toBe(m.account_username_invalid())
    }
  })

  it('checks the name, counting characters rather than bytes', () => {
    expect(errorsFor({ name: ' ' }).name).toBe(m.account_name_missing())
    expect(errorsFor({ name: 'ä'.repeat(100) }).name).toBeUndefined()
    expect(errorsFor({ name: '😀'.repeat(100) }).name).toBeUndefined()
    expect(errorsFor({ name: 'a'.repeat(101) }).name).toBe(m.account_too_long({ max: '100' }))
  })

  it('checks the password length in bytes', () => {
    const tooShort = '123456789'
    expect(errorsFor({ password: tooShort, confirmation: tooShort }).password).toBe(
      m.account_password_too_short({ min: '10' }),
    )
    const fiveUmlauts = 'ääääa'
    expect(errorsFor({ password: fiveUmlauts, confirmation: fiveUmlauts }).password).toBe(
      m.account_password_too_short({ min: '10' }),
    )
    const tenBytes = 'äääää'
    expect(errorsFor({ password: tenBytes, confirmation: tenBytes }).password).toBeUndefined()
    const longest = 'a'.repeat(1024)
    expect(errorsFor({ password: longest, confirmation: longest }).password).toBeUndefined()
    const tooLong = 'ä'.repeat(513)
    expect(errorsFor({ password: tooLong, confirmation: tooLong }).password).toBe(m.account_password_too_long())
  })

  it('needs the confirmation to match', () => {
    expect(errorsFor({ confirmation: 'correct horse ' }).confirmation).toBe(m.account_password_mismatch())
  })

  it('reports every problem at once', () => {
    expect(
      Object.keys(validateAccount({ username: '', name: '', password: '', confirmation: 'x' }).errors ?? {}),
    ).toEqual(['username', 'name', 'password', 'confirmation'])
  })
})
