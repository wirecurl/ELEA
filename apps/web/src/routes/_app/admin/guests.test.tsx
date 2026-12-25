import { screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const openGuests = (handlers: Parameters<typeof mockApi>[0]) => {
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/admin/guest-uploads': () => json(200, { enabled: false, toolsConfined: true }),
    ...handlers,
  })
  return { calls, ...renderApp('/admin/guests') }
}

describe('photos of guests', () => {
  it.each([
    [true, m.guests_enabled_description_confined, m.guests_enabled_description],
    [false, m.guests_enabled_description, m.guests_enabled_description_confined],
  ])('are allowed by an admin who is told what that means (tools confined: %s)', async (toolsConfined, told, not) => {
    const { calls, user } = openGuests({
      'GET /api/admin/guest-uploads': () => json(200, { enabled: false, toolsConfined }),
      'PATCH /api/admin/guest-uploads': () => json(200, { enabled: true, toolsConfined }),
    })
    const allowed = await screen.findByRole('switch', { name: m.guests_enabled() })
    expect(allowed.getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText(told())).toBeTruthy()
    expect(screen.queryByText(not())).toBeNull()

    await user.click(allowed)
    await waitFor(() => expect(allowed.getAttribute('aria-checked')).toBe('true'))
    expect(screen.getByText(told())).toBeTruthy()
    expect(calls.filter((call) => call.method === 'PATCH').map((call) => call.body)).toEqual([{ enabled: true }])
  })

  it('stay off when the server refuses', async () => {
    const { user } = openGuests({ 'PATCH /api/admin/guest-uploads': () => apiError(500, 'internal') })
    const allowed = await screen.findByRole('switch', { name: m.guests_enabled() })
    await user.click(allowed)
    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect(allowed.getAttribute('aria-checked')).toBe('false')
  })
})
