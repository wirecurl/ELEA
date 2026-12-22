import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatDate, formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { personal } from '@/test/timeline'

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

// The first visit loads the account's code, which takes over a second while the whole check runs at once.
const accountShown = () => screen.findByRole('heading', { level: 1, name: m.nav_account() }, { timeout: 5000 })

const outside = {
  'GET /api/me': () => json(200, me),
  'GET /api/libraries': () => json(200, [personal]),
  'GET /api/libraries/shared/invitations': () => json(200, []),
  'GET /api/devices': () => json(200, []),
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
