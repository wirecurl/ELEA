import { createMemoryHistory } from '@tanstack/react-router'
import { render } from '@testing-library/react'
import userEvent from '@testing-library/user-event'

import { App } from '@/app'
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
 * no notices for members of the shared library, no invitation into it for everyone else and no albums in the sidebar.
 * The timeline of the library, where the app starts, has no memories.
 */
export const shellApi = () => ({
  'GET /api/albums': () => json(200, []),
  'GET /api/me/notices?offset=0&limit=20': () => json(200, { notices: [], unseen: 0, hasMore: false }),
  'GET /api/libraries/shared/invitations': () => json(200, []),
  'GET /api/memories': () => json(200, []),
})

/** Renders the whole app at `path`, with `fetch` mocked by the caller. */
export function renderApp(path: string) {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }))
  const user = userEvent.setup()
  render(<App router={router} />)
  return { router, user }
}
