import { screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'

afterEach(() => {
  vi.unstubAllGlobals()
})

type User = ReturnType<typeof renderApp>['user']

async function openAccount(handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({ 'GET /api/me': () => json(200, me), ...handlers })
  const rendered = renderApp('/account')
  await screen.findByRole('heading', { level: 1, name: m.nav_account() })
  return { calls, ...rendered }
}

async function fillIn(user: User, values: Record<string, string>) {
  for (const [label, value] of Object.entries(values)) await user.type(screen.getByLabelText(label), value)
}

const passwords = {
  [m.field_current_password()]: 'old password',
  [m.field_changed_password()]: 'correct horse',
  [m.field_changed_password_confirmation()]: 'correct horse',
}

describe('account', () => {
  it('opens from the user menu', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    const { router, user } = renderApp('/')
    await user.click(await screen.findByRole('button', { name: m.user_menu_label() }))
    await user.click(await screen.findByRole('menuitem', { name: m.nav_account() }))

    expect(await screen.findByRole('heading', { level: 1, name: m.nav_account() })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/account')
  })
})

describe('changing the password', () => {
  it('sends the change, says so and empties the form', async () => {
    const { calls, user } = await openAccount({ 'POST /api/me/password': () => empty() })

    await fillIn(user, passwords)
    await user.click(screen.getByRole('button', { name: m.password_submit() }))

    expect(await screen.findByText(m.password_changed())).toBeTruthy()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({
      currentPassword: 'old password',
      newPassword: 'correct horse',
    })
    for (const label of Object.keys(passwords)) {
      expect(screen.getByLabelText<HTMLInputElement>(label).value).toBe('')
    }
  })

  it('says that other browsers are signed out', async () => {
    await openAccount()
    expect(screen.getByText(m.password_description())).toBeTruthy()
  })

  it('shows what is wrong before sending', async () => {
    const { calls, user } = await openAccount()

    await fillIn(user, { [m.field_changed_password()]: 'short', [m.field_changed_password_confirmation()]: 'other' })
    await user.click(screen.getByRole('button', { name: m.password_submit() }))

    expect(screen.getByText(m.password_current_missing())).toBeTruthy()
    expect(screen.getByText(m.account_password_too_short({ min: '10' }))).toBeTruthy()
    expect(screen.getByText(m.account_password_mismatch())).toBeTruthy()
    expect(calls.filter((call) => call.method === 'POST')).toEqual([])
  })

  it('marks a wrong current password at its field', async () => {
    const { user } = await openAccount({ 'POST /api/me/password': () => apiError(403, 'wrong_password') })

    await fillIn(user, passwords)
    await user.click(screen.getByRole('button', { name: m.password_submit() }))

    expect(await screen.findByText(m.error_wrong_password())).toBeTruthy()
    expect(screen.getByLabelText(m.field_current_password()).getAttribute('aria-invalid')).toBe('true')
    expect(screen.getAllByRole('alert').map((alert) => alert.textContent)).toEqual([m.error_wrong_password()])
    expect(screen.getByLabelText<HTMLInputElement>(m.field_changed_password()).value).toBe('correct horse')
  })

  it('explains other failures above the form', async () => {
    const { user } = await openAccount({ 'POST /api/me/password': () => apiError(429, 'too_many_attempts') })

    await fillIn(user, passwords)
    await user.click(screen.getByRole('button', { name: m.password_submit() }))

    expect(await screen.findByText(m.error_too_many_attempts())).toBeTruthy()
    expect(screen.getByLabelText(m.field_current_password()).getAttribute('aria-invalid')).toBe('false')
  })
})
