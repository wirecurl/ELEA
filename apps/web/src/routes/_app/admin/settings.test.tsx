import { screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const saved = { snapshotsEnabled: true, trashDays: 30 }

async function openSettings(patch?: (call: ApiCall) => Response | Promise<Response>) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/admin/settings': () => json(200, saved),
    ...(patch && { 'PATCH /api/admin/settings': patch }),
  })
  const rendered = renderApp('/admin/settings')
  await screen.findByRole('switch', { name: m.settings_snapshots_label() })
  return { calls, ...rendered }
}

const trashDays = () => screen.getByLabelText<HTMLInputElement>(m.settings_trash_days_label())
const save = () => screen.getByRole('button', { name: m.settings_save() })

describe('settings', () => {
  it('shows the saved settings', async () => {
    await openSettings()

    expect(screen.getByRole('switch', { name: m.settings_snapshots_label() }).getAttribute('aria-checked')).toBe('true')
    expect(trashDays().value).toBe('30')
    expect(save().hasAttribute('disabled')).toBe(true)
  })

  it('saves only what changed and says so', async () => {
    const { calls, user } = await openSettings((call) => json(200, { ...saved, ...Object(call.body) }))

    await user.click(screen.getByRole('switch', { name: m.settings_snapshots_label() }))
    await user.click(save())

    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
    expect(calls.find((call) => call.method === 'PATCH')?.body).toEqual({ snapshotsEnabled: false })
    await waitFor(() => expect(save().hasAttribute('disabled')).toBe(true))
  })

  it('saves the days in the trash', async () => {
    const { calls, user } = await openSettings((call) => json(200, { ...saved, ...Object(call.body) }))

    await user.clear(trashDays())
    await user.type(trashDays(), '90')
    await user.click(save())

    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
    expect(calls.find((call) => call.method === 'PATCH')?.body).toEqual({ trashDays: 90 })
  })

  it.each(['0', '366', '2.5', ''])('refuses %j days before sending', async (value) => {
    const { calls, user } = await openSettings()

    await user.clear(trashDays())
    if (value) await user.type(trashDays(), value)
    await user.click(save())

    expect(screen.getByText(m.settings_trash_days_invalid())).toBeTruthy()
    expect(trashDays().getAttribute('aria-invalid')).toBe('true')
    expect(calls.filter((call) => call.method === 'PATCH')).toEqual([])
  })

  it('marks days the server refuses at their field', async () => {
    const { user } = await openSettings(() => apiError(400, 'invalid_trash_days'))

    await user.clear(trashDays())
    await user.type(trashDays(), '60')
    await user.click(save())

    expect(await screen.findByText(m.error_invalid_trash_days())).toBeTruthy()
    expect(trashDays().getAttribute('aria-invalid')).toBe('true')
  })

  it('keeps the changes and says why when saving fails', async () => {
    const { user } = await openSettings(() => Promise.reject(new TypeError('Failed to fetch')))

    await user.click(screen.getByRole('switch', { name: m.settings_snapshots_label() }))
    await user.click(save())

    expect(await screen.findByText(m.error_network())).toBeTruthy()
    expect(screen.getByRole('switch', { name: m.settings_snapshots_label() }).getAttribute('aria-checked')).toBe(
      'false',
    )
    expect(save().hasAttribute('disabled')).toBe(false)
  })

  it('offers to try again when the settings cannot be loaded', async () => {
    let fail = true
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/admin/settings': () => (fail ? new Response('<html></html>', { status: 200 }) : json(200, saved)),
    })
    const { user } = renderApp('/admin/settings')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByRole('switch', { name: m.settings_snapshots_label() })).toBeTruthy()
  })
})
