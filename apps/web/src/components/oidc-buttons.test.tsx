import { screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { renderApp } from '@/test/app'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const AUTHENTIK = '01890a5d-ac96-774b-bcce-b302099a8301'
const PROVIDER_URL = 'https://auth.example.org/authorize?state=s'
const ready = () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false })
const providers = () =>
  json(200, [
    { id: AUTHENTIK, name: 'Authentik' },
    { id: '01890a5d-ac96-774b-bcce-b302099a8302', name: 'Pocket ID' },
  ])

type Handlers = Parameters<typeof mockApi>[0]

function openSignIn(path: string, handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/server': ready,
    'GET /api/me': () => apiError(401, 'unauthenticated'),
    'GET /api/auth/oidc/providers': providers,
    ...handlers,
  })
  const assign = vi.spyOn(window.location, 'assign').mockImplementation(() => undefined)
  return { calls, assign, ...renderApp(path) }
}

describe('signing in with a provider', () => {
  it('offers each provider and sends the browser there, asking to come back to the kept path', async () => {
    const { calls, assign, user } = openSignIn('/sign-in?redirect=%2Falbums', {
      [`POST /api/auth/oidc/providers/${AUTHENTIK}/sign-in`]: () => json(200, { url: PROVIDER_URL }),
    })

    expect(await screen.findByRole('button', { name: m.sign_in_oidc({ name: 'Pocket ID' }) })).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.sign_in_oidc({ name: 'Authentik' }) }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith(PROVIDER_URL))
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ redirect: '/albums' })
  })

  it('shows nothing of it when the server offers no provider', async () => {
    openSignIn('/sign-in', { 'GET /api/auth/oidc/providers': () => json(200, []) })

    expect(await screen.findByRole('button', { name: m.sign_in_submit() })).toBeTruthy()
    expect(screen.queryByText(m.sign_in_or())).toBeNull()
    expect(screen.queryByRole('button', { name: /Authentik/ })).toBeNull()
  })

  it('says why the provider could not be reached', async () => {
    const { assign, user } = openSignIn('/sign-in', {
      [`POST /api/auth/oidc/providers/${AUTHENTIK}/sign-in`]: () => apiError(502, 'oidc_unreachable'),
    })

    await user.click(await screen.findByRole('button', { name: m.sign_in_oidc({ name: 'Authentik' }) }))

    expect(await screen.findByText(m.error_oidc_unreachable())).toBeTruthy()
    expect(assign).not.toHaveBeenCalled()
  })

  it('says why a sign-in came back without a session', async () => {
    openSignIn('/sign-in?oidcError=oidc_identity_unknown&redirect=%2Falbums')
    expect(await screen.findByText(m.error_oidc_identity_unknown())).toBeTruthy()
  })

  it('drops an error parameter that is not a code', async () => {
    const { router } = openSignIn('/sign-in?oidcError=%3Cb%3Ehi%3C%2Fb%3E')

    expect(await screen.findByRole('button', { name: m.sign_in_submit() })).toBeTruthy()
    expect(router.state.location.search).toEqual({})
    expect(screen.queryByText(m.error_unexpected())).toBeNull()
  })
})
