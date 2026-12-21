import { createMemoryHistory } from '@tanstack/react-router'
import { render } from '@testing-library/react'
import userEvent from '@testing-library/user-event'

import { App } from '@/app'
import { createAppRouter } from '@/router'

export const me = {
  id: '01890a5d-ac96-774b-bcce-b302099a8057',
  username: 'anna',
  name: 'Anna Berg',
  isAdmin: false,
  personalLibraryId: '01890a5d-ac96-774b-bcce-b302099a8058',
}

/** Renders the whole app at `path`, with `fetch` mocked by the caller. */
export function renderApp(path: string) {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }))
  const user = userEvent.setup()
  render(<App router={router} />)
  return { router, user }
}
