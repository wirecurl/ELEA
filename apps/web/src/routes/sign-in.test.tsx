import { cleanup, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'
import { assertion, encoded, fakeWebAuthn, refusal, requestOptions } from '@/test/webauthn'

afterEach(() => {
  vi.unstubAllGlobals()
})

const ready = () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false })
const noProviders = () => json(200, [])

/** The pages a user lands on after signing in, with nothing in their library. */
const landing = {
  'GET /api/libraries': () => json(200, [personal]),
  ...shellApi(),
  'GET /api/timeline/buckets?scope=all': () => json(200, []),
  'GET /api/albums': () => json(200, []),
}

describe('sign-in', () => {
  it('is where the app sends a visitor without a session, keeping the path', async () => {
    mockApi({
      'GET /api/me': () => apiError(401, 'unauthenticated'),
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
    })
    const { router } = renderApp('/?view=all')

    expect(await screen.findByRole('heading', { name: m.sign_in_title() })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/sign-in')
    expect(router.state.location.search).toEqual({ redirect: '/?view=all' })
  })

  it('signs in with the lowercased username and returns to the kept path', async () => {
    let signedIn = false
    const calls = mockApi({
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
      'POST /api/auth/session': () => {
        signedIn = true
        return empty()
      },
      'GET /api/me': () => (signedIn ? json(200, me) : apiError(401, 'unauthenticated')),
      ...landing,
    })
    const { router, user } = renderApp('/sign-in?redirect=%2F%3Fview%3Dall')

    await user.type(await screen.findByLabelText(m.field_username()), ' Anna ')
    await user.type(screen.getByLabelText(m.field_password()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    await waitFor(() => expect(router.state.location.href).toBe('/?view=all'))
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ username: 'anna', password: 'correct horse' })
  })

  it('goes to the start page instead of another site', async () => {
    mockApi({
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
      'POST /api/auth/session': () => empty(),
      'GET /api/me': () => json(200, me),
      ...landing,
    })
    const { router, user } = renderApp('/sign-in?redirect=https%3A%2F%2Fevil.example%2F')

    await user.type(await screen.findByLabelText(m.field_username()), 'anna')
    await user.type(screen.getByLabelText(m.field_password()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    await waitFor(() => expect(router.state.location.href).toBe('/'))
  })

  it('asks for both fields before sending anything', async () => {
    const calls = mockApi({ 'GET /api/server': ready, 'GET /api/auth/oidc/providers': noProviders })
    const { user } = renderApp('/sign-in')

    await user.click(await screen.findByRole('button', { name: m.sign_in_submit() }))

    expect(screen.getByText(m.sign_in_username_missing())).toBeTruthy()
    expect(screen.getByText(m.sign_in_password_missing())).toBeTruthy()
    expect(screen.getByLabelText(m.field_username()).getAttribute('aria-invalid')).toBe('true')
    expect(calls.filter((call) => call.method === 'POST')).toEqual([])
  })

  it.each([
    ['invalid_credentials', 401, m.error_invalid_credentials],
    ['too_many_attempts', 429, m.error_too_many_attempts],
  ])('explains %s', async (code, status, message) => {
    mockApi({
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
      'POST /api/auth/session': () => apiError(status, code),
    })
    const { router, user } = renderApp('/sign-in')

    await user.type(await screen.findByLabelText(m.field_username()), 'anna')
    await user.type(screen.getByLabelText(m.field_password()), 'wrong password')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    expect(await screen.findByText(message())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/sign-in')
  })

  it('explains when the server cannot be reached', async () => {
    mockApi({
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
      'POST /api/auth/session': () => Promise.reject(new TypeError('Failed to fetch')),
    })
    const { user } = renderApp('/sign-in')

    await user.type(await screen.findByLabelText(m.field_username()), 'anna')
    await user.type(screen.getByLabelText(m.field_password()), 'secret password')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    expect(await screen.findByText(m.error_network())).toBeTruthy()
  })
})

describe('signing in with a passkey', () => {
  const offered = () => json(200, { version: '0.1.0', needsSetup: false, passkeys: true })
  const challenge = (index: number) => json(200, { challengeId: `challenge ${index}`, options: requestOptions })

  /** The sign-in page of a server with passkeys, counting the challenges it hands out. */
  function openSignIn(handlers: Parameters<typeof mockApi>[0] = {}) {
    let challenges = 0
    let signedIn = false
    const calls = mockApi({
      'GET /api/server': offered,
      'GET /api/auth/oidc/providers': noProviders,
      ...landing,
      'POST /api/auth/passkey/challenge': () => challenge(++challenges),
      'POST /api/auth/passkey': () => {
        signedIn = true
        return empty()
      },
      'GET /api/me': () => (signedIn ? json(200, me) : apiError(401, 'unauthenticated')),
      ...handlers,
    })
    const rendered = renderApp('/sign-in?redirect=%2Falbums')
    const challenged = () => calls.filter((call) => call.path === '/api/auth/passkey/challenge').length
    return { calls, challenged, ...rendered }
  }

  const passkeyButton = () => screen.findByRole('button', { name: m.sign_in_passkey() })

  it('is not offered when the server has no passkeys', async () => {
    fakeWebAuthn()
    mockApi({ 'GET /api/server': ready, 'GET /api/auth/oidc/providers': noProviders })
    renderApp('/sign-in')

    expect(await screen.findByRole('button', { name: m.sign_in_submit() })).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.sign_in_passkey() })).toBeNull()
  })

  it('is not offered in a browser without passkeys', async () => {
    openSignIn()

    expect(await screen.findByRole('button', { name: m.sign_in_submit() })).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.sign_in_passkey() })).toBeNull()
  })

  it('signs in with the picked passkey and returns to the kept path', async () => {
    const { get } = fakeWebAuthn()
    get.mockResolvedValueOnce(assertion('key one', 'user handle'))
    const { calls, router, user } = openSignIn()

    await user.click(await passkeyButton())

    await waitFor(() => expect(router.state.location.href).toBe('/albums'))
    expect(calls.find((call) => call.path === '/api/auth/passkey')?.body).toEqual({
      challengeId: 'challenge 1',
      credential: {
        id: encoded('key one'),
        clientDataJSON: encoded('client data'),
        authenticatorData: encoded('authenticator data'),
        signature: encoded('signature'),
        userHandle: encoded('user handle'),
      },
    })
    expect(get.mock.calls[0]?.[0]?.publicKey?.rpId).toBe('localhost')
  })

  it('stays quiet when the browser prompt was cancelled', async () => {
    fakeWebAuthn()
    const { calls, user } = openSignIn()

    await user.click(await passkeyButton())

    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.sign_in_passkey() }).hasAttribute('disabled')).toBe(false),
    )
    expect(screen.queryByRole('alert')).toBeNull()
    expect(calls.some((call) => call.path === '/api/auth/passkey')).toBe(false)
  })

  it.each([
    ['the server refuses the passkey', 401, 'passkey_rejected', m.error_passkey_rejected],
    ['the challenge ran out', 410, 'passkey_challenge_expired', m.error_passkey_challenge_expired],
    ['there were too many attempts', 429, 'too_many_attempts', m.error_too_many_attempts],
  ])('explains when %s', async (_, status, code, message) => {
    const { get } = fakeWebAuthn()
    get.mockResolvedValueOnce(assertion())
    const { router, user } = openSignIn({ 'POST /api/auth/passkey': () => apiError(status, code) })

    await user.click(await passkeyButton())

    expect(await screen.findByText(message())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/sign-in')
  })

  it('explains when the page is not at the server’s own address', async () => {
    const { get } = fakeWebAuthn()
    get.mockRejectedValueOnce(refusal('SecurityError'))
    const { user } = openSignIn()

    await user.click(await passkeyButton())

    expect(await screen.findByText(m.passkey_error_address())).toBeTruthy()
  })

  it('offers passkeys in the username field’s autofill', async () => {
    const { get } = fakeWebAuthn({ conditional: true })
    get.mockResolvedValueOnce(assertion())
    const { calls, router } = openSignIn()

    await waitFor(() => expect(router.state.location.href).toBe('/albums'))
    expect(get.mock.calls[0]?.[0]?.mediation).toBe('conditional')
    expect(calls.find((call) => call.path === '/api/auth/passkey')?.body).toMatchObject({ challengeId: 'challenge 1' })
    // The address changes before the page does.
    await waitFor(() => expect(screen.queryByLabelText(m.field_username())).toBeNull())
  })

  it('names webauthn in the username field’s autocomplete', async () => {
    fakeWebAuthn({ conditional: true })
    openSignIn()

    expect((await screen.findByLabelText(m.field_username())).getAttribute('autocomplete')).toBe('username webauthn')
  })

  it('lets the button take over from the waiting autofill', async () => {
    const { get } = fakeWebAuthn({ conditional: true })
    const { challenged, router, user } = openSignIn()
    await waitFor(() => expect(get).toHaveBeenCalledTimes(1))
    // Like a browser, refuse a second request while the first still waits.
    get.mockImplementationOnce(() =>
      get.mock.calls[0]?.[0]?.signal?.aborted ? Promise.resolve(assertion()) : Promise.reject(refusal()),
    )

    await user.click(await passkeyButton())

    await waitFor(() => expect(router.state.location.href).toBe('/albums'))
    expect(get.mock.calls[0]?.[0]?.signal?.aborted).toBe(true)
    expect(get.mock.calls[1]?.[0]?.mediation).toBeUndefined()
    expect(challenged()).toBe(2)
  })

  it('offers autofill again after the button prompt was cancelled', async () => {
    const { get } = fakeWebAuthn({ conditional: true })
    const { user } = openSignIn()
    await waitFor(() => expect(get).toHaveBeenCalledTimes(1))

    await user.click(await passkeyButton())

    await waitFor(() => expect(get).toHaveBeenCalledTimes(3))
    expect(get.mock.calls[2]?.[0]?.mediation).toBe('conditional')
    expect(get.mock.calls[2]?.[0]?.signal?.aborted).toBe(false)
  })

  it('offers autofill again after a refused passkey, and says why', async () => {
    const { get } = fakeWebAuthn({ conditional: true })
    get.mockResolvedValueOnce(assertion())
    openSignIn({ 'POST /api/auth/passkey': () => apiError(401, 'passkey_rejected') })

    expect(await screen.findByText(m.error_passkey_rejected())).toBeTruthy()
    await waitFor(() => expect(get).toHaveBeenCalledTimes(2))
    expect(get.mock.calls[1]?.[0]?.mediation).toBe('conditional')
  })

  it('does not keep asking a server that cannot start autofill, and the button says why', async () => {
    fakeWebAuthn({ conditional: true })
    const { challenged, user } = openSignIn({
      'POST /api/auth/passkey/challenge': () => apiError(429, 'too_many_attempts'),
    })
    await waitFor(() => expect(challenged()).toBe(1))
    expect(screen.queryByRole('alert')).toBeNull()

    await user.click(await passkeyButton())

    expect(await screen.findByText(m.error_too_many_attempts())).toBeTruthy()
    await waitFor(() => expect(challenged()).toBe(3))
  })

  it('takes a fresh challenge before the waiting autofill’s runs out', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const { get } = fakeWebAuthn({ conditional: true })
      const { challenged } = openSignIn()
      await waitFor(() => expect(get).toHaveBeenCalledTimes(1))

      await vi.advanceTimersByTimeAsync(4 * 60 * 1000)

      await waitFor(() => expect(get).toHaveBeenCalledTimes(2))
      expect(get.mock.calls[0]?.[0]?.signal?.aborted).toBe(true)
      expect(challenged()).toBe(2)
      expect(screen.queryByRole('alert')).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('stops waiting in autofill when the page goes away', async () => {
    const { get } = fakeWebAuthn({ conditional: true })
    openSignIn()
    await waitFor(() => expect(get).toHaveBeenCalledTimes(1))

    cleanup()

    expect(get.mock.calls[0]?.[0]?.signal?.aborted).toBe(true)
  })
})
