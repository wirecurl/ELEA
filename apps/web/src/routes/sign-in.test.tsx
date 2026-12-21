import { screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'

afterEach(() => {
  vi.unstubAllGlobals()
})

const ready = () => json(200, { version: '0.1.0', needsSetup: false })

describe('sign-in', () => {
  it('is where the app sends a visitor without a session, keeping the path', async () => {
    mockApi({ 'GET /api/me': () => apiError(401, 'unauthenticated'), 'GET /api/server': ready })
    const { router } = renderApp('/?view=all')

    expect(await screen.findByRole('heading', { name: m.sign_in_title() })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/sign-in')
    expect(router.state.location.search).toEqual({ redirect: '/?view=all' })
  })

  it('signs in with the lowercased username and returns to the kept path', async () => {
    let signedIn = false
    const calls = mockApi({
      'GET /api/server': ready,
      'POST /api/auth/session': () => {
        signedIn = true
        return empty()
      },
      'GET /api/me': () => (signedIn ? json(200, me) : apiError(401, 'unauthenticated')),
    })
    const { router, user } = renderApp('/sign-in?redirect=%2F%3Fview%3Dall')

    await user.type(await screen.findByLabelText(m.field_username()), ' Anna ')
    await user.type(screen.getByLabelText(m.field_password()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    await waitFor(() => expect(router.state.location.href).toBe('/?view=all'))
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ username: 'anna', password: 'correct horse' })
  })

  it('goes to the start page instead of another site', async () => {
    mockApi({ 'GET /api/server': ready, 'POST /api/auth/session': () => empty(), 'GET /api/me': () => json(200, me) })
    const { router, user } = renderApp('/sign-in?redirect=https%3A%2F%2Fevil.example%2F')

    await user.type(await screen.findByLabelText(m.field_username()), 'anna')
    await user.type(screen.getByLabelText(m.field_password()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    await waitFor(() => expect(router.state.location.href).toBe('/'))
  })

  it('asks for both fields before sending anything', async () => {
    const calls = mockApi({ 'GET /api/server': ready })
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
    mockApi({ 'GET /api/server': ready, 'POST /api/auth/session': () => apiError(status, code) })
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
      'POST /api/auth/session': () => Promise.reject(new TypeError('Failed to fetch')),
    })
    const { user } = renderApp('/sign-in')

    await user.type(await screen.findByLabelText(m.field_username()), 'anna')
    await user.type(screen.getByLabelText(m.field_password()), 'secret password')
    await user.click(screen.getByRole('button', { name: m.sign_in_submit() }))

    expect(await screen.findByText(m.error_network())).toBeTruthy()
  })
})
