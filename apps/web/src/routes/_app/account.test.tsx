import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Passkey } from '@/lib/api/schema.gen'
import { formatDate, formatDateTime } from '@/lib/format'
import { defaultPasskeyName } from '@/lib/passkeys'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, noGuests, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'
import {
  assertion,
  attestation,
  creationOptions,
  encoded,
  fakeWebAuthn,
  refusal,
  requestOptions,
} from '@/test/webauthn'

afterEach(() => {
  vi.unstubAllGlobals()
})

const phone = {
  id: '01890a5d-ac96-774b-bcce-b302099a8101',
  name: "Anna's iPhone",
  platform: 'ios',
  createdAt: '2026-11-02T08:00:00Z',
  lastSeenAt: '2026-12-21T19:30:00Z',
  current: false,
}
const laptop = { ...phone, id: '01890a5d-ac96-774b-bcce-b302099a8102', name: 'Work laptop', platform: 'linux' }

type User = ReturnType<typeof renderApp>['user']

const accountShown = () => screen.findByRole('heading', { level: 1, name: m.nav_account() })

const server = (passkeys: boolean) => () => json(200, { version: '0.1.0', needsSetup: false, passkeys })

const outside = {
  'GET /api/server': server(false),
  'GET /api/me': () => json(200, me),
  'GET /api/libraries': () => json(200, [personal]),
  ...shellApi(),
  'GET /api/devices': () => json(200, []),
  'GET /api/me/deleted-files': () => json(200, { count: 0 }),
  'GET /api/exports': () => json(200, []),
  'GET /api/me/notice-settings': () => json(200, { trashed: true }),
  'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
  'GET /api/auth/oidc/providers': () => json(200, []),
}

async function openAccount(handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({ ...outside, ...handlers })
  const rendered = renderApp('/account')
  await accountShown()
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
    mockApi({ ...outside, 'GET /api/timeline/buckets?scope=all': () => json(200, []) })
    const { router, user } = renderApp('/')
    await user.click(await screen.findByRole('button', { name: m.user_menu_label() }))
    await user.click(await screen.findByRole('menuitem', { name: m.nav_account() }))

    expect(await accountShown()).toBeTruthy()
    expect(router.state.location.pathname).toBe('/account')
  })
})

describe('the sidebar', () => {
  const navigation = () => within(screen.getByRole('list', { name: m.nav_library() }))
  const links = () =>
    navigation()
      .getAllByRole('link')
      .map((link) => link.textContent)
  const toggle = (name: string) => screen.findByRole('switch', { name })
  const all = [
    m.nav_photos(),
    m.nav_albums(),
    m.nav_collections(),
    m.nav_people(),
    m.nav_places(),
    m.nav_favourites(),
    m.nav_archive(),
    m.nav_hidden(),
    m.nav_duplicates(),
    m.nav_trash(),
  ]

  it('hides a page and shows it again, and never offers to hide the photos or the hidden ones', async () => {
    let hidden: unknown = []
    const { calls, user } = await openAccount({
      'GET /api/me/navigation': () => json(200, { hidden }),
      'PUT /api/me/navigation': (call) => {
        hidden = (call.body as { hidden: unknown }).hidden
        return json(200, call.body)
      },
    })
    expect(links()).toEqual(all)
    expect((await toggle(m.nav_archive())).getAttribute('aria-checked')).toBe('true')
    expect(screen.queryByRole('switch', { name: m.nav_photos() })).toBeNull()
    expect(screen.queryByRole('switch', { name: m.nav_hidden() })).toBeNull()
    expect(screen.queryByRole('switch', { name: m.nav_guests() })).toBeNull()

    await user.click(await toggle(m.nav_archive()))
    await waitFor(() => expect(links()).toEqual(all.filter((name) => name !== m.nav_archive())))
    await user.click(await toggle(m.nav_trash()))
    await waitFor(() => expect(links()).not.toContain(m.nav_trash()))
    await user.click(await toggle(m.nav_archive()))
    await waitFor(() => expect(links()).toEqual(all.filter((name) => name !== m.nav_trash())))

    expect(calls.filter((call) => call.method === 'PUT').map((call) => call.body)).toEqual([
      { hidden: ['archive'] },
      { hidden: ['archive', 'trash'] },
      { hidden: ['trash'] },
    ])
  })

  it('offers the photos of guests once there may be some', async () => {
    await openAccount({ 'GET /api/guest-files?limit=1': () => json(200, { ...noGuests, enabled: true }) })

    expect(await toggle(m.nav_guests())).toBeTruthy()
    expect(links()).toContain(m.nav_guests())
  })

  it('stays as it was when saving fails and says why', async () => {
    const { user } = await openAccount({ 'PUT /api/me/navigation': () => apiError(500, 'internal') })

    await user.click(await toggle(m.nav_places()))

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect((await toggle(m.nav_places())).getAttribute('aria-checked')).toBe('true')
    expect(links()).toEqual(all)
  })

  it('shows everything when the choice cannot be loaded', async () => {
    await openAccount({ 'GET /api/me/navigation': () => apiError(500, 'internal') })

    expect(links()).toEqual(all)
    expect(await screen.findByText(m.error_internal())).toBeTruthy()
  })
})

describe('notifications', () => {
  const trashedSwitch = () => screen.findByRole('switch', { name: m.notice_settings_trashed() })

  it('turns telling of trashed photos off for every client', async () => {
    let trashed = true
    const { calls, user } = await openAccount({
      'GET /api/me/notice-settings': () => json(200, { trashed }),
      'PUT /api/me/notice-settings': (call) => {
        trashed = false
        return json(200, call.body)
      },
    })

    expect((await trashedSwitch()).getAttribute('aria-checked')).toBe('true')
    await user.click(await trashedSwitch())

    expect(calls.filter((call) => call.method === 'PUT').map((call) => call.body)).toEqual([{ trashed: false }])
    await waitFor(async () => expect((await trashedSwitch()).getAttribute('aria-checked')).toBe('false'))
  })

  it('keeps the setting when saving it fails and says why', async () => {
    const { user } = await openAccount({ 'PUT /api/me/notice-settings': () => apiError(500, 'internal') })

    await user.click(await trashedSwitch())

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect((await trashedSwitch()).getAttribute('aria-checked')).toBe('true')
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

describe('the backup of devices', () => {
  const backup = { activeAt: '2026-12-21T19:00:00Z', report: null, silent: false, unused: false }
  const row = async (name: string) => {
    const item = (await screen.findByText(name)).closest<HTMLElement>('[role=listitem]')
    if (!item) throw new Error('the device')
    return within(item)
  }

  it('says when a device last backed up and what is left', async () => {
    const report = { waiting: 1200, failed: 1, leftOut: 2 }
    const devices = [
      { ...phone, name: 'busy', backup: { ...backup, report } },
      { ...phone, id: '2', name: 'done', backup: { ...backup, report: { waiting: 0, failed: 0, leftOut: 0 } } },
      { ...phone, id: '3', name: 'old app', backup: { ...backup, silent: true } },
      { ...laptop, backup: null },
    ]
    await openAccount({ 'GET /api/devices': () => json(200, devices) })

    const last = m.devices_backup({ date: formatDateTime(backup.activeAt) })
    const busy = [
      last,
      m.devices_backup_waiting({ count: 1200, shown: '1,200' }),
      m.devices_backup_failed({ count: 1, shown: '1' }),
      m.devices_backup_left_out({ count: 2, shown: '2' }),
    ]
    expect((await row('busy')).getByText(busy.join(' · '), { exact: false })).toBeTruthy()
    expect((await row('done')).getByText(`${last} · ${m.devices_backup_done()}`, { exact: false })).toBeTruthy()
    const old = await row('old app')
    expect(old.getByText(last, { exact: false }).textContent.endsWith(last)).toBe(true)
    expect(old.getByText(m.devices_silent())).toBeTruthy()
    const desktop = await row(laptop.name)
    expect(desktop.queryByText(last, { exact: false })).toBeNull()
    expect(desktop.queryByRole('button', { name: m.devices_unused_label({ name: laptop.name }) })).toBeNull()
  })

  it('takes note that a device is no longer used, and that it is again', async () => {
    let unused = false
    const { calls, user } = await openAccount({
      'GET /api/devices': () => json(200, [{ ...phone, backup: { ...backup, unused } }]),
      [`PUT /api/devices/${phone.id}/use`]: () => {
        unused = !unused
        return empty()
      },
    })
    const { name } = phone

    await user.click(await screen.findByRole('button', { name: m.devices_unused_label({ name }) }))
    expect(await screen.findByText(m.devices_unused_done({ name }))).toBeTruthy()
    expect(await (await row(name)).findByText(m.devices_unused())).toBeTruthy()
    await user.click(await screen.findByRole('button', { name: m.devices_used_label({ name }) }))
    expect(await screen.findByText(m.devices_used_done({ name }))).toBeTruthy()

    expect(calls.filter((call) => call.method === 'PUT').map((call) => call.body)).toEqual([
      { unused: true },
      { unused: false },
    ])
  })
})

describe('devices', () => {
  it('lists the signed-in apps with platform and times', async () => {
    await openAccount({ 'GET /api/devices': () => json(200, [phone, { ...laptop, current: true }]) })

    const section = screen.getByRole('region', { name: m.devices_title() })
    const items = await within(section).findAllByRole('listitem')
    expect(items).toHaveLength(2)
    const [first, second] = items
    if (!first || !second) throw new Error('expected two devices')
    expect(within(first).getByText(phone.name)).toBeTruthy()
    expect(
      within(first).getByText(
        m.devices_last_seen({ platform: m.platform_ios(), date: formatDateTime(phone.lastSeenAt) }),
        { exact: false },
      ),
    ).toBeTruthy()
    expect(
      within(first).getByText(m.devices_created({ date: formatDate(phone.createdAt) }), { exact: false }),
    ).toBeTruthy()
    expect(within(first).queryByText(m.devices_current())).toBeNull()
    expect(within(second).getByText(m.platform_linux(), { exact: false })).toBeTruthy()
    expect(within(second).getByText(m.devices_current())).toBeTruthy()
  })

  it('says when no app is signed in', async () => {
    await openAccount()
    expect(await screen.findByText(m.devices_empty_title())).toBeTruthy()
  })

  it('offers to try again when the list cannot be loaded', async () => {
    let fail = true
    const { user } = await openAccount({
      'GET /api/devices': () => (fail ? new Response('<html></html>', { status: 200 }) : json(200, [phone])),
    })

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByText(phone.name)).toBeTruthy()
  })

  it('signs out a device after asking', async () => {
    let devices = [phone, laptop]
    const { calls, user } = await openAccount({
      'GET /api/devices': () => json(200, devices),
      [`DELETE /api/devices/${phone.id}`]: () => {
        devices = [laptop]
        return empty()
      },
    })

    await user.click(await screen.findByRole('button', { name: m.devices_revoke_label({ name: phone.name }) }))
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(m.devices_revoke_title({ name: phone.name }))).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.devices_revoke() }))

    expect(await screen.findByText(m.devices_revoked({ name: phone.name }))).toBeTruthy()
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: m.devices_revoke_label({ name: phone.name }) })).toBeNull(),
    )
    expect(calls.filter((call) => call.method === 'DELETE')).toHaveLength(1)
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
  })

  it('leaves the device alone when the question is cancelled', async () => {
    const { calls, user } = await openAccount({ 'GET /api/devices': () => json(200, [phone]) })

    await user.click(await screen.findByRole('button', { name: m.devices_revoke_label({ name: phone.name }) }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.ui_cancel() }))

    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(calls.filter((call) => call.method === 'DELETE')).toEqual([])
    expect(screen.getByText(phone.name)).toBeTruthy()
  })

  it('updates the list when the device was already signed out', async () => {
    let devices = [phone]
    const { user } = await openAccount({
      'GET /api/devices': () => json(200, devices),
      [`DELETE /api/devices/${phone.id}`]: () => {
        devices = []
        return apiError(404, 'device_not_found')
      },
    })

    await user.click(await screen.findByRole('button', { name: m.devices_revoke_label({ name: phone.name }) }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.devices_revoke() }))

    expect(await screen.findByText(m.error_device_not_found())).toBeTruthy()
    expect(await screen.findByText(m.devices_empty_title())).toBeTruthy()
  })

  it('keeps the device and says why when signing it out fails', async () => {
    const { user } = await openAccount({
      'GET /api/devices': () => json(200, [phone]),
      [`DELETE /api/devices/${phone.id}`]: () => Promise.reject(new TypeError('Failed to fetch')),
    })

    await user.click(await screen.findByRole('button', { name: m.devices_revoke_label({ name: phone.name }) }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.devices_revoke() }))

    expect(await screen.findByText(m.error_network())).toBeTruthy()
    expect(screen.getByText(phone.name)).toBeTruthy()
  })
})

const lastUsedAt = '2026-12-21T19:30:00Z'
const fingerprint: Passkey = {
  id: '01890a5d-ac96-774b-bcce-b302099a8201',
  name: 'Firefox on Linux',
  createdAt: '2026-11-02T08:00:00Z',
  lastUsedAt,
}
const phoneKey: Passkey = {
  ...fingerprint,
  id: '01890a5d-ac96-774b-bcce-b302099a8202',
  name: 'Phone',
  lastUsedAt: null,
}

const registration = () => json(200, { challengeId: '01890a5d-ac96-774b-bcce-b302099a8301', options: creationOptions })

const confirmationChallenge = {
  challengeId: '01890a5d-ac96-774b-bcce-b302099a8302',
  options: { ...requestOptions, allowCredentials: [{ type: 'public-key', id: encoded('key one') }] },
}
const confirmation = () => json(200, confirmationChallenge)

/** The account page of a server that offers passkeys, with `passkeys` registered. */
function openPasskeys(passkeys: Passkey[], handlers: Parameters<typeof mockApi>[0] = {}) {
  return openAccount({
    'GET /api/server': server(true),
    'GET /api/me/passkeys': () => json(200, passkeys),
    ...handlers,
  })
}

const passkeyActions = (name: string) => screen.findByRole('button', { name: m.passkeys_actions({ name }) })

describe('passkeys', () => {
  it('stay hidden when the server does not offer them', async () => {
    fakeWebAuthn()
    const { calls } = await openAccount()

    expect(screen.queryByText(m.passkeys_title())).toBeNull()
    expect(calls.some((call) => call.path === '/api/me/passkeys')).toBe(false)
  })

  it('are listed with when they were added and last used', async () => {
    fakeWebAuthn()
    await openPasskeys([fingerprint, phoneKey])

    const section = await screen.findByRole('region', { name: m.passkeys_title() })
    const items = await within(section).findAllByRole('listitem')
    expect(items).toHaveLength(2)
    const [first, second] = items
    if (!first || !second) throw new Error('expected two passkeys')
    expect(within(first).getByText(fingerprint.name)).toBeTruthy()
    const lastUsed = m.passkeys_last_used({ date: formatDateTime(lastUsedAt) })
    expect(within(first).getByText(lastUsed, { exact: false })).toBeTruthy()
    const created = m.passkeys_created({ date: formatDate(fingerprint.createdAt) })
    expect(within(first).getByText(created, { exact: false })).toBeTruthy()
    expect(within(second).getByText(phoneKey.name)).toBeTruthy()
    expect(within(second).getByText(m.passkeys_never_used(), { exact: false })).toBeTruthy()
  })

  it('say when there are none', async () => {
    fakeWebAuthn()
    await openPasskeys([])

    expect(await screen.findByText(m.passkeys_empty_title())).toBeTruthy()
    expect(screen.getByText(m.passkeys_description())).toBeTruthy()
  })

  it('promise no password to an account without one', async () => {
    fakeWebAuthn()
    await openPasskeys([], {
      'GET /api/me/sign-in-methods': () => json(200, { password: false, identities: [] }),
    })

    expect(await screen.findByText(m.passkeys_description_no_password())).toBeTruthy()
    expect(screen.queryByText(m.passkeys_description())).toBeNull()
  })

  it('are added after the password is confirmed, named after the browser', async () => {
    const { create } = fakeWebAuthn()
    create.mockResolvedValueOnce(attestation('new key'))
    let confirmed = false
    let passkeys: Passkey[] = []
    const added = { ...fingerprint, name: defaultPasskeyName(navigator.userAgent), lastUsedAt: null }
    const { calls, user } = await openPasskeys([], {
      'GET /api/me/passkeys': () => json(200, passkeys),
      'POST /api/me/passkeys/registration': () => (confirmed ? registration() : apiError(403, 'confirmation_required')),
      'POST /api/me/confirmation': () => {
        confirmed = true
        return empty()
      },
      'POST /api/me/passkeys': () => {
        passkeys = [added]
        return json(201, added)
      },
    })

    await user.click(await screen.findByText(m.passkeys_add()))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(m.confirm_title())).toBeTruthy()
    expect(within(dialog).queryByRole('button', { name: m.confirm_with_passkey() })).toBeNull()
    await user.type(within(dialog).getByLabelText(m.field_password()), 'correct horse')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))

    expect(await screen.findByText(m.passkeys_added({ name: added.name }))).toBeTruthy()
    expect(await screen.findByText(added.name)).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(calls.find((call) => call.path === '/api/me/confirmation')?.body).toEqual({
      password: 'correct horse',
      purpose: 'account',
    })
    expect(calls.find((call) => call.method === 'POST' && call.path === '/api/me/passkeys')?.body).toEqual({
      challengeId: '01890a5d-ac96-774b-bcce-b302099a8301',
      name: added.name,
      credential: {
        id: encoded('new key'),
        clientDataJSON: encoded('client data'),
        attestationObject: encoded('attestation object'),
      },
    })
  })

  it('mark a wrong password at its field and add nothing', async () => {
    const { create } = fakeWebAuthn()
    const { user } = await openPasskeys([], {
      'POST /api/me/passkeys/registration': () => apiError(403, 'confirmation_required'),
      'POST /api/me/confirmation': () => apiError(403, 'wrong_password'),
    })

    await user.click(await screen.findByText(m.passkeys_add()))
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))
    expect(within(dialog).getByText(m.sign_in_password_missing())).toBeTruthy()

    await user.type(within(dialog).getByLabelText(m.field_password()), 'wrong')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))

    expect(await within(dialog).findByText(m.error_wrong_password())).toBeTruthy()
    expect(within(dialog).getByLabelText(m.field_password()).getAttribute('aria-invalid')).toBe('true')
    expect(create).not.toHaveBeenCalled()
  })

  it('are added after confirming with a passkey on an account without a password', async () => {
    const { create, get } = fakeWebAuthn()
    get.mockResolvedValueOnce(assertion('key one'))
    create.mockResolvedValueOnce(attestation('new key'))
    let confirmed = false
    const added = { ...phoneKey, id: '01890a5d-ac96-774b-bcce-b302099a8203', name: 'Laptop' }
    const { calls, user } = await openPasskeys([fingerprint], {
      'GET /api/me/sign-in-methods': () => json(200, { password: false, identities: [] }),
      'POST /api/me/passkeys/registration': () => (confirmed ? registration() : apiError(403, 'confirmation_required')),
      'POST /api/me/confirmation/passkey/challenge': confirmation,
      'POST /api/me/confirmation/passkey': () => {
        confirmed = true
        return empty()
      },
      'POST /api/me/passkeys': () => json(201, added),
    })

    await user.click(await screen.findByRole('button', { name: m.passkeys_add() }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).queryByLabelText(m.field_password())).toBeNull()
    expect(within(dialog).queryByText(m.confirm_unavailable())).toBeNull()
    await user.click(within(dialog).getByRole('button', { name: m.confirm_with_passkey() }))

    expect(await screen.findByText(m.passkeys_added({ name: added.name }))).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    const allowed = get.mock.calls[0]?.[0]?.publicKey?.allowCredentials ?? []
    expect(allowed.map(({ id }) => new TextDecoder().decode(id))).toEqual(['key one'])
    expect(calls.find((call) => call.path === '/api/me/confirmation/passkey')?.body).toEqual({
      challengeId: confirmationChallenge.challengeId,
      credential: {
        id: encoded('key one'),
        clientDataJSON: encoded('client data'),
        authenticatorData: encoded('authenticator data'),
        signature: encoded('signature'),
        userHandle: encoded('user handle'),
      },
      purpose: 'account',
    })
    expect(calls.some((call) => call.path === '/api/me/confirmation')).toBe(false)
  })

  it('say nothing when the passkey prompt of a confirmation was cancelled', async () => {
    fakeWebAuthn()
    const { calls, user } = await openPasskeys([fingerprint], {
      'POST /api/me/passkeys/registration': () => apiError(403, 'confirmation_required'),
      'POST /api/me/confirmation/passkey/challenge': confirmation,
    })

    await user.click(await screen.findByRole('button', { name: m.passkeys_add() }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByLabelText(m.field_password())).toBeTruthy()
    const button = within(dialog).getByRole('button', { name: m.confirm_with_passkey() })
    await user.click(button)

    await waitFor(() => expect(calls.some((call) => call.path === '/api/me/confirmation/passkey/challenge')).toBe(true))
    await waitFor(() => expect(button.hasAttribute('disabled')).toBe(false))
    expect(within(dialog).queryByRole('alert')).toBeNull()
    expect(calls.some((call) => call.path === '/api/me/confirmation/passkey')).toBe(false)
  })

  it('explain when the server refuses the passkey of a confirmation', async () => {
    const { create, get } = fakeWebAuthn()
    get.mockResolvedValueOnce(assertion('key one'))
    const { user } = await openPasskeys([fingerprint], {
      'POST /api/me/passkeys/registration': () => apiError(403, 'confirmation_required'),
      'POST /api/me/confirmation/passkey/challenge': confirmation,
      'POST /api/me/confirmation/passkey': () => apiError(403, 'passkey_rejected'),
    })

    await user.click(await screen.findByRole('button', { name: m.passkeys_add() }))
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_with_passkey() }))

    expect(await within(dialog).findByText(m.error_passkey_rejected())).toBeTruthy()
    expect(create).not.toHaveBeenCalled()
  })

  it('say nothing when the browser prompt was cancelled', async () => {
    fakeWebAuthn()
    const { calls, user } = await openPasskeys([], { 'POST /api/me/passkeys/registration': registration })

    await user.click(await screen.findByText(m.passkeys_add()))

    await waitFor(() => expect(screen.getByText(m.passkeys_add()).hasAttribute('disabled')).toBe(false))
    expect(calls.some((call) => call.method === 'POST' && call.path === '/api/me/passkeys')).toBe(false)
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.getByText(m.passkeys_empty_title())).toBeTruthy()
  })

  it('explain when the device already has one for the account', async () => {
    const { create } = fakeWebAuthn()
    create.mockRejectedValueOnce(refusal('InvalidStateError'))
    const { user } = await openPasskeys([fingerprint], { 'POST /api/me/passkeys/registration': registration })

    await user.click(await screen.findByRole('button', { name: m.passkeys_add() }))

    expect(await screen.findByText(m.passkey_error_exists_here())).toBeTruthy()
  })

  it('explain when the server refuses the new one', async () => {
    const { create } = fakeWebAuthn()
    create.mockResolvedValueOnce(attestation())
    const { user } = await openPasskeys([], {
      'POST /api/me/passkeys/registration': registration,
      'POST /api/me/passkeys': () => apiError(400, 'passkey_rejected'),
    })

    await user.click(await screen.findByText(m.passkeys_add()))

    expect(await screen.findByText(m.error_passkey_rejected())).toBeTruthy()
  })

  it('cannot be added beyond ten', async () => {
    fakeWebAuthn()
    const ten = Array.from({ length: 10 }, (_, index) => ({
      ...phoneKey,
      id: `${phoneKey.id.slice(0, -2)}${10 + index}`,
    }))
    await openPasskeys(ten)

    expect(await screen.findByText(m.passkeys_limit())).toBeTruthy()
    expect(screen.getByRole('button', { name: m.passkeys_add() }).hasAttribute('disabled')).toBe(true)
  })

  it('cannot be added in a browser without them', async () => {
    await openPasskeys([fingerprint])

    expect(await screen.findByText(m.passkeys_unsupported())).toBeTruthy()
    expect(screen.getByRole('button', { name: m.passkeys_add() }).hasAttribute('disabled')).toBe(true)
    expect(await screen.findByText(fingerprint.name)).toBeTruthy()
  })

  it('cannot be added to an empty list in a browser without them', async () => {
    await openPasskeys([])

    expect((await screen.findByText(m.passkeys_add())).hasAttribute('disabled')).toBe(true)
  })

  it('are renamed', async () => {
    fakeWebAuthn()
    let passkeys = [fingerprint]
    const { calls, user } = await openPasskeys([], {
      'GET /api/me/passkeys': () => json(200, passkeys),
      [`PATCH /api/me/passkeys/${fingerprint.id}`]: () => {
        passkeys = [{ ...fingerprint, name: 'Laptop' }]
        return json(200, passkeys[0])
      },
    })

    await user.click(await passkeyActions(fingerprint.name))
    await user.click(await screen.findByRole('menuitem', { name: m.passkeys_rename() }))
    const dialog = await screen.findByRole('dialog')
    const name = within(dialog).getByLabelText(m.name())
    await user.clear(name)
    await user.type(name, 'Laptop')
    await user.click(within(dialog).getByRole('button', { name: m.passkeys_rename() }))

    expect(await screen.findByText('Laptop')).toBeTruthy()
    expect(calls.find((call) => call.method === 'PATCH')?.body).toEqual({ name: 'Laptop' })
  })

  it('are deleted after asking', async () => {
    fakeWebAuthn()
    let passkeys = [fingerprint, phoneKey]
    const { calls, user } = await openPasskeys([], {
      'GET /api/me/passkeys': () => json(200, passkeys),
      [`DELETE /api/me/passkeys/${fingerprint.id}`]: () => {
        passkeys = [phoneKey]
        return empty()
      },
    })

    await user.click(await passkeyActions(fingerprint.name))
    await user.click(await screen.findByRole('menuitem', { name: m.passkeys_delete() }))
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(m.passkeys_delete_title({ name: fingerprint.name }))).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.passkeys_delete() }))

    expect(await screen.findByText(m.passkeys_deleted({ name: fingerprint.name }))).toBeTruthy()
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: m.passkeys_actions({ name: fingerprint.name }) })).toBeNull(),
    )
    expect(calls.filter((call) => call.method === 'DELETE')).toHaveLength(1)
  })

  it('update the list when one was already deleted', async () => {
    fakeWebAuthn()
    let passkeys = [fingerprint]
    const { user } = await openPasskeys([], {
      'GET /api/me/passkeys': () => json(200, passkeys),
      [`DELETE /api/me/passkeys/${fingerprint.id}`]: () => {
        passkeys = []
        return apiError(404, 'passkey_not_found')
      },
    })

    await user.click(await passkeyActions(fingerprint.name))
    await user.click(await screen.findByRole('menuitem', { name: m.passkeys_delete() }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.passkeys_delete() }))

    expect(await screen.findByText(m.error_passkey_not_found())).toBeTruthy()
    expect(await screen.findByText(m.passkeys_empty_title())).toBeTruthy()
  })
})

describe('files deleted for good', () => {
  const section = () => screen.findByRole('region', { name: m.deleted_files_title() })

  it('take no room while there are none', async () => {
    const { calls } = await openAccount()

    await waitFor(() => expect(calls.some(({ path }) => path === '/api/me/deleted-files')).toBe(true))
    expect(screen.queryByRole('region', { name: m.deleted_files_title() })).toBeNull()
  })

  it('are backed up again after asking', async () => {
    let count = 1234
    const { calls, user } = await openAccount({
      'GET /api/me/deleted-files': () => json(200, { count }),
      'DELETE /api/me/deleted-files': () => {
        count = 0
        return empty()
      },
    })
    expect(within(await section()).getByText(m.deleted_files_count({ count, shown: '1,234' }))).toBeTruthy()

    await user.click(within(await section()).getByRole('button', { name: m.deleted_files_forget() }))
    const dialog = await screen.findByRole('alertdialog', { name: m.deleted_files_forget_title() })
    expect(calls.some(({ method }) => method === 'DELETE')).toBe(false)
    await user.click(within(dialog).getByRole('button', { name: m.deleted_files_forget() }))

    expect(await screen.findByText(m.deleted_files_forgotten())).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('region', { name: m.deleted_files_title() })).toBeNull())
  })

  it('stay left out when taking it back fails, and say why', async () => {
    const { user } = await openAccount({
      'GET /api/me/deleted-files': () => json(200, { count: 1 }),
      'DELETE /api/me/deleted-files': () => apiError(500, 'internal'),
    })
    await user.click(within(await section()).getByRole('button', { name: m.deleted_files_forget() }))
    const dialog = await screen.findByRole('alertdialog')
    await user.click(within(dialog).getByRole('button', { name: m.deleted_files_forget() }))

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect(await section()).toBeTruthy()
  })
})
