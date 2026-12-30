import { createMemoryHistory } from '@tanstack/react-router'
import { render, screen } from '@testing-library/react'
import userEvent, { type UserEvent } from '@testing-library/user-event'

import { App } from '@/app'
import type { GuestFilePage } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { createAppRouter } from '@/router'

import { json, type mockApi } from './api'

export const me = {
  id: '01890a5d-ac96-774b-bcce-b302099a8057',
  username: 'anna',
  name: 'Anna Berg',
  isAdmin: false,
  personalLibraryId: '01890a5d-ac96-774b-bcce-b302099a8058',
}

/** What the server is able to do, which the menus of photos ask. */
export const serverApi = {
  'GET /api/server': () =>
    json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 12, copying: 2, linking: 1 }),
}

/**
 * Answers the requests the signed-in shell makes besides `/api/me` and `/api/libraries`, which tests set themselves:
 * no notices, no invitation into the shared library for who is not in it, no albums in the sidebar, nothing hidden from
 * it and no photos of guests.
 * The timeline of the library, where the app starts, has no memories, and the user no presets.
 */
export const shellApi = (): Parameters<typeof mockApi>[0] => ({
  'GET /api/albums': () => json(200, []),
  'GET /api/me/navigation': () => json(200, { hidden: [] }),
  'GET /api/me/notices?offset=0&limit=20': () =>
    json(200, { notices: [], unseen: 0, alerts: [], albums: [], guests: [], hasMore: false }),
  'GET /api/guest-files?limit=1': () => json(200, noGuests),
  'GET /api/libraries/shared/invitations': () => json(200, []),
  'GET /api/memories': () => json(200, []),
  'GET /api/presets': () => json(200, []),
  'GET /api/pins': () => json(200, []),
  ...serverApi,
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

/** The button in the header that tells the libraries shown, or nothing while the page does not have one. */
export const libraryFilter = (shown: string) => screen.queryByRole('button', { name: m.library_filter({ shown }) })

/** Chooses `next` where `shown` is, as `m.library_*` names them. */
export async function chooseLibrary(user: UserEvent, shown: string, next: string) {
  await user.click(await screen.findByRole('button', { name: m.library_filter({ shown }) }))
  await user.click(await screen.findByRole('menuitemradio', { name: next }))
}
