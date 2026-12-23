import { focusManager } from '@tanstack/react-query'
import { act, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
  focusManager.setFocused(undefined)
})

const TOKEN = 'k3v9-token'
const INVITATION = `/api/invitations/${TOKEN}`
const noProviders = () => json(200, [])

async function fillIn(user: ReturnType<typeof renderApp>['user'], values: Record<string, string>) {
  for (const [label, value] of Object.entries(values)) {
    await user.type(screen.getByLabelText(label), value)
  }
}

describe('invitation', () => {
  it('asks the first user to create the administrator account', async () => {
    mockApi({ [`GET ${INVITATION}`]: () => json(200, { admin: true }), 'GET /api/auth/oidc/providers': noProviders })
    renderApp(`/invite/${TOKEN}`)

    expect(await screen.findByRole('heading', { name: m.invite_admin_title() })).toBeTruthy()
  })

  it('welcomes an invited member', async () => {
    mockApi({ [`GET ${INVITATION}`]: () => json(200, { admin: false }), 'GET /api/auth/oidc/providers': noProviders })
    renderApp(`/invite/${TOKEN}`)

    expect(await screen.findByRole('heading', { name: m.invite_title() })).toBeTruthy()
    expect(screen.getByText(m.invite_description({ product: PRODUCT_NAME }))).toBeTruthy()
  })

  it('keeps the form when the window regains focus', async () => {
    const calls = mockApi({
      [`GET ${INVITATION}`]: () => json(200, { admin: false }),
      'GET /api/auth/oidc/providers': noProviders,
    })
    renderApp(`/invite/${TOKEN}`)
    await screen.findByRole('heading', { name: m.invite_title() })

    await act(async () => {
      focusManager.setFocused(false)
      focusManager.setFocused(true)
      await new Promise((resolve) => setTimeout(resolve, 0))
    })

    expect(calls.filter((call) => call.path === INVITATION)).toHaveLength(1)
  })

  it('escapes the token in the request', async () => {
    const calls = mockApi({
      'GET /api/invitations/a%2Fb%3Fc': () => json(200, { admin: false }),
      'GET /api/auth/oidc/providers': noProviders,
    })
    renderApp('/invite/a%2Fb%3Fc')

    expect(await screen.findByRole('heading', { name: m.invite_title() })).toBeTruthy()
    expect(calls[0]?.path).toBe('/api/invitations/a%2Fb%3Fc')
  })

  it.each([
    ['invitation_not_found', 404, m.error_invitation_not_found],
    ['invitation_expired', 410, m.error_invitation_expired],
    ['invitation_used', 410, m.error_invitation_used],
  ])('explains %s and offers sign-in', async (code, status, message) => {
    mockApi({
      [`GET ${INVITATION}`]: () => apiError(status, code),
      [`GET ${INVITATION}/backup`]: () => apiError(status, code),
    })
    renderApp(`/invite/${TOKEN}`)

    expect(await screen.findByRole('heading', { name: m.invite_invalid_title() })).toBeTruthy()
    expect(screen.getByText(message())).toBeTruthy()
    expect(screen.getByRole('link', { name: m.invite_sign_in() }).getAttribute('href')).toBe('/sign-in')
  })

  it('creates the account, signs in and opens the app', async () => {
    const calls = mockApi({
      [`GET ${INVITATION}`]: () => json(200, { admin: true }),
      'GET /api/auth/oidc/providers': noProviders,
      [`POST ${INVITATION}/accept`]: () => json(201, { ...me, isAdmin: true }),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/timeline/buckets?scope=all': () => json(200, []),
    })
    const { router, user } = renderApp(`/invite/${TOKEN}`)
    await screen.findByRole('heading', { name: m.invite_admin_title() })

    await fillIn(user, {
      [m.field_username()]: 'Anna',
      [m.field_name()]: ' Anna Berg ',
      [m.field_new_password()]: 'correct horse',
      [m.field_password_confirmation()]: 'correct horse',
    })
    await user.click(screen.getByRole('button', { name: m.invite_submit() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({
      username: 'anna',
      name: 'Anna Berg',
      password: 'correct horse',
    })
    // The answer already signed the user in; the app does not ask again.
    expect(calls.some((call) => call.path === '/api/me')).toBe(false)
  })

  it('shows what is wrong before sending', async () => {
    const calls = mockApi({
      [`GET ${INVITATION}`]: () => json(200, { admin: false }),
      'GET /api/auth/oidc/providers': noProviders,
    })
    const { user } = renderApp(`/invite/${TOKEN}`)
    await screen.findByRole('heading', { name: m.invite_title() })

    await fillIn(user, {
      [m.field_username()]: 'anna berg',
      [m.field_new_password()]: 'short',
      [m.field_password_confirmation()]: 'other',
    })
    await user.click(screen.getByRole('button', { name: m.invite_submit() }))

    expect(screen.getByText(m.account_username_invalid())).toBeTruthy()
    expect(screen.getByText(m.account_name_missing())).toBeTruthy()
    expect(screen.getByText(m.account_password_too_short({ min: '10' }))).toBeTruthy()
    expect(screen.getByText(m.account_password_mismatch())).toBeTruthy()
    expect(screen.queryByText(m.account_password_hint({ min: '10' }))).toBeNull()
    expect(calls.filter((call) => call.method === 'POST')).toEqual([])
  })

  it('marks a taken username at its field', async () => {
    mockApi({
      [`GET ${INVITATION}`]: () => json(200, { admin: false }),
      'GET /api/auth/oidc/providers': noProviders,
      [`POST ${INVITATION}/accept`]: () => apiError(409, 'username_taken'),
    })
    const { router, user } = renderApp(`/invite/${TOKEN}`)
    await screen.findByRole('heading', { name: m.invite_title() })

    await fillIn(user, {
      [m.field_username()]: 'anna',
      [m.field_name()]: 'Anna',
      [m.field_new_password()]: 'correct horse',
      [m.field_password_confirmation()]: 'correct horse',
    })
    await user.click(screen.getByRole('button', { name: m.invite_submit() }))

    expect(await screen.findByText(m.error_username_taken())).toBeTruthy()
    expect(screen.getByLabelText(m.field_username()).getAttribute('aria-invalid')).toBe('true')
    expect(screen.getAllByRole('alert').map((alert) => alert.textContent)).toEqual([m.error_username_taken()])
    expect(router.state.location.pathname).toBe(`/invite/${TOKEN}`)
  })

  it('explains an invitation that expired while filling in the form', async () => {
    mockApi({
      [`GET ${INVITATION}`]: () => json(200, { admin: false }),
      'GET /api/auth/oidc/providers': noProviders,
      [`POST ${INVITATION}/accept`]: () => apiError(410, 'invitation_expired'),
    })
    const { user } = renderApp(`/invite/${TOKEN}`)
    await screen.findByRole('heading', { name: m.invite_title() })

    await fillIn(user, {
      [m.field_username()]: 'anna',
      [m.field_name()]: 'Anna',
      [m.field_new_password()]: 'correct horse',
      [m.field_password_confirmation()]: 'correct horse',
    })
    await user.click(screen.getByRole('button', { name: m.invite_submit() }))

    expect(await screen.findByText(m.error_invitation_expired())).toBeTruthy()
  })
})
