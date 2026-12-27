import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const REQUEST = 'the-request-token'
const PAGE = `/app-sign-in?request=${REQUEST}`
const API = `/api/auth/app-sign-ins/${REQUEST}`
const BACK = 'http://127.0.0.1:49152/callback'
const LAPTOP = { deviceName: "Anna's laptop", platform: 'linux' }

function open(path: string, handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
    'GET /api/me': () => json(200, me),
    [`GET ${API}`]: () => json(200, LAPTOP),
    'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
    'GET /api/auth/oidc/providers': () => json(200, []),
    ...handlers,
  })
  const assign = vi.spyOn(window.location, 'assign').mockImplementation(() => undefined)
  return { calls, assign, ...renderApp(path) }
}

const title = () => m.app_sign_in_title({ device: "Anna's laptop" })

describe('app sign-in', () => {
  it('names the app, its system and the account it signs in to', async () => {
    open(PAGE)

    expect(await screen.findByRole('heading', { name: title() })).toBeTruthy()
    expect(
      screen.getByText(m.app_sign_in_description({ product: PRODUCT_NAME, platform: m.platform_linux() })),
    ).toBeTruthy()
    expect(
      screen.getByText(m.app_sign_in_account({ name: me.name, username: me.username }), { exact: false }),
    ).toBeTruthy()
  })

  it('sends a visitor without a session to sign-in and back here after', async () => {
    mockApi({
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
      'GET /api/me': () => apiError(401, 'unauthenticated'),
      'GET /api/auth/oidc/providers': () => json(200, []),
    })
    const { router } = renderApp(PAGE)

    expect(await screen.findByRole('heading', { name: m.sign_in_title() })).toBeTruthy()
    expect(router.state.location.search).toEqual({ redirect: PAGE })
  })

  it('confirms first, then sends the browser to the app with the code', async () => {
    let confirmed = false
    const { calls, assign, user } = open(PAGE, {
      [`POST ${API}/approval`]: () =>
        confirmed ? json(200, { url: `${BACK}?code=c&state=s` }) : apiError(403, 'confirmation_required'),
      'POST /api/me/confirmation': () => {
        confirmed = true
        return empty()
      },
    })

    await user.click(await screen.findByRole('button', { name: m.app_sign_in_approve() }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(m.app_sign_in_confirm_reason())).toBeTruthy()
    await user.type(within(dialog).getByLabelText(m.field_password()), 'correct horse')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith(`${BACK}?code=c&state=s`))
    expect(await screen.findByRole('status')).toHaveProperty('textContent', m.app_sign_in_returning())
    expect(calls.filter((call) => call.path === `${API}/approval`)).toHaveLength(2)
    expect(screen.getByRole('button', { name: m.ui_cancel() })).toHaveProperty('disabled', true)
  })

  it('confirms at a provider and comes back to this page', async () => {
    const provider = '01890a5d-ac96-774b-bcce-b302099a9001'
    const { calls, assign, user } = open(PAGE, {
      [`POST ${API}/approval`]: () => apiError(403, 'confirmation_required'),
      'GET /api/me/sign-in-methods': () => json(200, { password: false, identities: [{ providerId: provider }] }),
      'GET /api/auth/oidc/providers': () => json(200, [{ id: provider, name: 'Pocket ID' }]),
      [`POST /api/me/oidc-identities/${provider}/confirmation`]: () =>
        json(200, { url: 'https://pocket.example.org/authorize' }),
    })

    await user.click(await screen.findByRole('button', { name: m.app_sign_in_approve() }))
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_with_provider({ name: 'Pocket ID' }) }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://pocket.example.org/authorize'))
    const started = calls.find((call) => call.path === `/api/me/oidc-identities/${provider}/confirmation`)
    expect(started?.body).toEqual({ redirect: PAGE, purpose: 'account' })
  })

  it('says when the provider confirmed it', async () => {
    open(`${PAGE}&oidc=confirmed`)
    expect(await screen.findByText(m.app_sign_in_confirmed())).toBeTruthy()
  })

  it('says why a confirmation at the provider failed', async () => {
    open(`${PAGE}&oidcError=oidc_identity_mismatch`)
    expect(await screen.findByText(m.error_oidc_identity_mismatch())).toBeTruthy()
    expect(screen.queryByText(m.app_sign_in_confirmed())).toBeNull()
  })

  it('cancels by sending the browser to the app with the refusal', async () => {
    const { assign, user } = open(PAGE, {
      [`DELETE ${API}`]: () => json(200, { url: `${BACK}?error=access_denied&state=s` }),
    })

    await user.click(await screen.findByRole('button', { name: m.ui_cancel() }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith(`${BACK}?error=access_denied&state=s`))
  })

  it.each([
    ['an unknown or answered request', PAGE],
    ['a page without a request', '/app-sign-in'],
  ])('tells the person to start again in the app after %s', async (_, path) => {
    open(path, { [`GET ${API}`]: () => apiError(404, 'app_sign_in_not_found') })

    expect(await screen.findByRole('heading', { name: m.app_sign_in_ended_title() })).toBeTruthy()
    expect(screen.getByText(m.error_app_sign_in_not_found())).toBeTruthy()
    expect(screen.getByRole('link', { name: m.app_sign_in_home() }).getAttribute('href')).toBe('/')
  })

  it('ends when the request ran out while the page was open', async () => {
    const { user } = open(PAGE, { [`POST ${API}/approval`]: () => apiError(404, 'app_sign_in_not_found') })

    await user.click(await screen.findByRole('button', { name: m.app_sign_in_approve() }))

    expect(await screen.findByRole('heading', { name: m.app_sign_in_ended_title() })).toBeTruthy()
  })

  it('switches to another account and comes back', async () => {
    const { router, user } = open(PAGE, { 'DELETE /api/auth/session': () => empty() })

    await user.click(await screen.findByRole('button', { name: m.app_sign_in_switch() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/sign-in'))
    expect(router.state.location.search).toEqual({ redirect: PAGE })
  })
})
