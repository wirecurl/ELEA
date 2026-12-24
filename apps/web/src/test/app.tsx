import { createMemoryHistory } from '@tanstack/react-router'
import { render } from '@testing-library/react'
import userEvent from '@testing-library/user-event'

import { App } from '@/app'
import type { GuestFilePage } from '@/lib/api/schema.gen'
import { createAppRouter } from '@/router'

import { json } from './api'

export const me = {
  id: '01890a5d-ac96-774b-bcce-b302099a8057',
  username: 'anna',
  name: 'Anna Berg',
  isAdmin: false,
  personalLibraryId: '01890a5d-ac96-774b-bcce-b302099a8058',
}

/**
 * Answers the requests the signed-in shell makes besides `/api/me` and `/api/libraries`, which tests set themselves:
 * no notices, no invitation into the shared library for who is not in it, no albums in the sidebar, nothing hidden from
 * it and no photos of guests.
 * The timeline of the library, where the app starts, has no memories, and the user no presets.
 */
export const shellApi = () => ({
  'GET /api/albums': () => json(200, []),
  'GET /api/me/navigation': () => json(200, { hidden: [] }),
  'GET /api/me/notices?offset=0&limit=20': () =>
    json(200, { notices: [], unseen: 0, alerts: [], albums: [], guests: [], hasMore: false }),
  'GET /api/guest-files?limit=1': () => json(200, noGuests),
  'GET /api/libraries/shared/invitations': () => json(200, []),
  'GET /api/memories': () => json(200, []),
  'GET /api/presets': () => json(200, []),
})

/** What the server tells of guests while no admin lets them add anything. */
export const noGuests: GuestFilePage = {
  enabled: false,
  waiting: 0,
  refused: 0,
  files: [],
  batches: [],
  hasMore: false,
}

/** Renders the whole app at `path`, with `fetch` mocked by the caller. */
export function renderApp(path: string) {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }))
  const user = userEvent.setup()
  render(<App router={router} />)
  return { router, user }
}
