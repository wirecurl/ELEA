import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatDate } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const AUTHENTIK = '01890a5d-ac96-774b-bcce-b302099a8301'
const POCKET = '01890a5d-ac96-774b-bcce-b302099a8302'
const OLD = '01890a5d-ac96-774b-bcce-b302099a8303'
const LINKED_AT = '2026-12-01T10:00:00Z'
const identity = (providerId: string, providerName: string) => ({ providerId, providerName, linkedAt: LINKED_AT })

type Handlers = Parameters<typeof mockApi>[0]

async function openAccount(path = '/account', handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/devices': () => json(200, []),
    'GET /api/me/deleted-files': () => json(200, { count: 0 }),
    'GET /api/exports': () => json(200, []),
    'GET /api/me/notice-settings': () => json(200, { trashed: true }),
    'GET /api/auth/oidc/providers': () =>
      json(200, [
        { id: AUTHENTIK, name: 'Authentik' },
        { id: POCKET, name: 'Pocket ID' },
      ]),
    'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [identity(AUTHENTIK, 'Authentik')] }),
    ...handlers,
  })
  const assign = vi.spyOn(window.location, 'assign').mockImplementation(() => undefined)
  const rendered = renderApp(path)
  await screen.findByRole('heading', { name: m.oidc_account_title() })
  return { calls, assign, ...rendered }
}

const row = (name: string) =>
  waitFor(() => {
    const item = screen.getAllByRole('listitem').find((element) => within(element).queryByText(name))
    if (!item) throw new Error(`no row for ${name}`)
    return item
  })

const deletes = (calls: ApiCall[]) => calls.filter((call) => call.method === 'DELETE')

describe('sign-in providers on the account page', () => {
  it('shows which providers are connected and connects another at the provider', async () => {
    const { assign, user } = await openAccount('/account', {
      [`POST /api/me/oidc-identities/${POCKET}`]: () => json(200, { url: 'https://pocket.example.org/authorize' }),
    })

    const connected = await row('Authentik')
    expect(within(connected).getByText(m.oidc_account_connected({ date: formatDate(LINKED_AT) }))).toBeTruthy()
    const other = await row('Pocket ID')
    expect(within(other).getByText(m.oidc_account_not_connected())).toBeTruthy()

    await user.click(within(other).getByRole('button', { name: m.oidc_account_connect() }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://pocket.example.org/authorize'))
  })

  it('lists an identity at a provider that is turned off, so it can still be disconnected', async () => {
    await openAccount('/account', {
      'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [identity(OLD, 'Old login')] }),
    })

    expect(within(await row('Old login')).getByRole('button', { name: m.oidc_account_disconnect() })).toBeTruthy()
  })

  it('disconnects after asking, and says why the server refused', async () => {
    let answer = () => apiError(409, 'last_sign_in_method')
    const { calls, user } = await openAccount('/account', {
      [`DELETE /api/me/oidc-identities/${AUTHENTIK}`]: () => answer(),
    })
    const disconnect = async () => {
      await user.click(within(await row('Authentik')).getByRole('button', { name: m.oidc_account_disconnect() }))
      const confirm = await screen.findByRole('alertdialog')
      expect(within(confirm).getByText(m.oidc_account_disconnect_description({ name: 'Authentik' }))).toBeTruthy()
      await user.click(within(confirm).getByRole('button', { name: m.oidc_account_disconnect() }))
    }

    await disconnect()
    expect(await screen.findByText(m.error_last_sign_in_method())).toBeTruthy()

    answer = () => empty()
    await disconnect()
    expect(await screen.findByText(m.oidc_account_disconnected({ name: 'Authentik' }))).toBeTruthy()
    expect(deletes(calls)).toHaveLength(2)
  })

  it('says once that a connection worked, and takes the outcome out of the address', async () => {
    const { router } = await openAccount('/account?oidc=linked')

    expect(await screen.findByText(m.oidc_account_linked())).toBeTruthy()
    await waitFor(() => expect(router.state.location.search).toEqual({}))
  })

  it('says why a connection failed', async () => {
    const { router } = await openAccount('/account?oidcError=oidc_identity_taken')

    expect(await screen.findByText(m.error_oidc_identity_taken())).toBeTruthy()
    await waitFor(() => expect(router.state.location.search).toEqual({}))
    expect(screen.getByText(m.error_oidc_identity_taken())).toBeTruthy()
  })

  it('asks to confirm before connecting, then connects', async () => {
    let confirmed = false
    const { calls, assign, user } = await openAccount('/account', {
      [`POST /api/me/oidc-identities/${POCKET}`]: () =>
        confirmed ? json(200, { url: 'https://pocket.example.org/authorize' }) : apiError(403, 'confirmation_required'),
      'POST /api/me/confirmation': () => {
        confirmed = true
        return empty()
      },
    })

    await user.click(within(await row('Pocket ID')).getByRole('button', { name: m.oidc_account_connect() }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(m.confirm_reason_link({ name: 'Pocket ID' }))).toBeTruthy()
    expect(within(dialog).getByRole('button', { name: m.confirm_with_provider({ name: 'Authentik' }) })).toBeTruthy()
    expect(within(dialog).queryByRole('button', { name: m.confirm_with_provider({ name: 'Pocket ID' }) })).toBeNull()
    await user.type(within(dialog).getByLabelText(m.field_password()), 'correct horse')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://pocket.example.org/authorize'))
    expect(calls.find((call) => call.path === '/api/me/confirmation')?.body).toEqual({
      password: 'correct horse',
      purpose: 'account',
    })
    expect(screen.queryByText(m.error_confirmation_required())).toBeNull()
  })

  it('confirms by signing in again at a connected provider', async () => {
    const { calls, assign, user } = await openAccount('/account', {
      [`POST /api/me/oidc-identities/${POCKET}`]: () => apiError(403, 'confirmation_required'),
      [`POST /api/me/oidc-identities/${AUTHENTIK}/confirmation`]: () =>
        json(200, { url: 'https://authentik.example.org/authorize?prompt=login' }),
    })

    await user.click(within(await row('Pocket ID')).getByRole('button', { name: m.oidc_account_connect() }))
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_with_provider({ name: 'Authentik' }) }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://authentik.example.org/authorize?prompt=login'))
    expect(calls.some((call) => call.path === '/api/me/confirmation')).toBe(false)
  })

  it('says once that the confirmation worked', async () => {
    const { router } = await openAccount('/account?oidc=confirmed')

    expect(await screen.findByText(m.oidc_account_confirmed())).toBeTruthy()
    await waitFor(() => expect(router.state.location.search).toEqual({}))
  })

  it('says why a confirmation failed', async () => {
    await openAccount('/account?oidcError=oidc_identity_mismatch')

    expect(await screen.findByText(m.error_oidc_identity_mismatch())).toBeTruthy()
  })

  it('shows nothing when no provider is set up and nothing is connected', async () => {
    mockApi({
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/devices': () => json(200, []),
      'GET /api/me/deleted-files': () => json(200, { count: 0 }),
      'GET /api/exports': () => json(200, []),
      'GET /api/me/notice-settings': () => json(200, { trashed: true }),
      'GET /api/auth/oidc/providers': () => json(200, []),
      'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
    })
    renderApp('/account')

    expect(await screen.findByRole('heading', { name: m.password_title() })).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('heading', { name: m.oidc_account_title() })).toBeNull())
  })
})

describe('an account without a password', () => {
  it('sets one without asking for a current one', async () => {
    let password = false
    const { calls, user } = await openAccount('/account', {
      'GET /api/me/sign-in-methods': () => json(200, { password, identities: [identity(AUTHENTIK, 'Authentik')] }),
      'POST /api/me/password': () => {
        password = true
        return empty()
      },
    })

    expect(await screen.findByRole('heading', { name: m.password_set_title() })).toBeTruthy()
    expect(screen.queryByLabelText(m.field_current_password())).toBeNull()
    await user.type(screen.getByLabelText(m.field_changed_password()), 'correct horse')
    await user.type(screen.getByLabelText(m.field_changed_password_confirmation()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.password_set_submit() }))

    expect(await screen.findByText(m.password_set())).toBeTruthy()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ newPassword: 'correct horse' })
    expect(await screen.findByRole('heading', { name: m.password_title() })).toBeTruthy()
    expect(screen.getByLabelText(m.field_current_password())).toBeTruthy()
  })
})

describe('confirming without a password', () => {
  it('offers only the connected providers that are on', async () => {
    const { calls, assign, user } = await openAccount('/account', {
      'GET /api/me/sign-in-methods': () =>
        json(200, { password: false, identities: [identity(AUTHENTIK, 'Authentik'), identity(OLD, 'Old login')] }),
      'POST /api/me/password': () => apiError(403, 'confirmation_required'),
      [`POST /api/me/oidc-identities/${AUTHENTIK}/confirmation`]: () =>
        json(200, { url: 'https://authentik.example.org/authorize' }),
    })

    await screen.findByRole('heading', { name: m.password_set_title() })
    await user.type(screen.getByLabelText(m.field_changed_password()), 'correct horse')
    await user.type(screen.getByLabelText(m.field_changed_password_confirmation()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.password_set_submit() }))
    const dialog = await screen.findByRole('dialog')

    expect(within(dialog).getByText(m.confirm_reason_password())).toBeTruthy()
    expect(within(dialog).queryByLabelText(m.field_password())).toBeNull()
    expect(within(dialog).queryByRole('button', { name: m.confirm_submit() })).toBeNull()
    expect(within(dialog).queryByRole('button', { name: m.confirm_with_provider({ name: 'Old login' }) })).toBeNull()
    expect(within(dialog).getByText(m.confirm_provider_hint())).toBeTruthy()
    expect(screen.queryByText(m.error_confirmation_required())).toBeNull()
    await user.click(within(dialog).getByRole('button', { name: m.confirm_with_provider({ name: 'Authentik' }) }))

    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://authentik.example.org/authorize'))
    expect(calls.filter((call) => call.path === '/api/me/password')).toHaveLength(1)
  })

  it('says when there is no way to confirm', async () => {
    const { user } = await openAccount('/account', {
      'GET /api/me/sign-in-methods': () => json(200, { password: false, identities: [identity(OLD, 'Old login')] }),
      'POST /api/me/password': () => apiError(403, 'confirmation_required'),
    })

    await screen.findByRole('heading', { name: m.password_set_title() })
    await user.type(screen.getByLabelText(m.field_changed_password()), 'correct horse')
    await user.type(screen.getByLabelText(m.field_changed_password_confirmation()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.password_set_submit() }))
    const dialog = await screen.findByRole('dialog')

    expect(within(dialog).getByText(m.confirm_unavailable())).toBeTruthy()
    expect(within(dialog).queryByRole('button', { name: m.confirm_submit() })).toBeNull()
    expect(within(dialog).queryByRole('button', { name: m.confirm_with_provider({ name: 'Old login' }) })).toBeNull()
  })
})
