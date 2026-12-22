import { screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { renderApp } from '@/test/app'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('setup', () => {
  it('is shown on a fresh server, with the commands to run', async () => {
    mockApi({
      'GET /api/me': () => apiError(401, 'unauthenticated'),
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: true }),
    })
    const { router } = renderApp('/')

    expect(await screen.findByRole('heading', { name: m.setup_title({ product: PRODUCT_NAME }) })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/setup')
    expect(screen.getByText('elea-server invite-admin')).toBeTruthy()
    expect(screen.getByText('docker exec <container> elea-server invite-admin')).toBeTruthy()
    expect(screen.getByText('elea-server restore <snapshot>')).toBeTruthy()
  })

  it('leads on once the server is set up', async () => {
    mockApi({
      'GET /api/me': () => apiError(401, 'unauthenticated'),
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false }),
      'GET /api/auth/oidc/providers': () => json(200, []),
    })
    const { router } = renderApp('/setup')

    await waitFor(() => expect(router.state.location.pathname).toBe('/sign-in'))
  })

  it('shows the error page when the server answers unexpectedly', async () => {
    mockApi({ 'GET /api/server': () => new Response('<html></html>', { status: 200 }) })
    renderApp('/setup')

    expect(await screen.findByText(m.error_title())).toBeTruthy()
    expect(screen.getByText(m.error_invalid_response())).toBeTruthy()
  })
})
