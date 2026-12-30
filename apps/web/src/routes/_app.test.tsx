import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { PRODUCT_NAME } from '@/lib/product'
import { THEME_STORAGE_KEY } from '@/lib/theme'
import { COPIED_COLOUR_KEY, copyColour } from '@/lib/copied-colour'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { idle } from '@/test/restore'
import { FakeEventSource } from '@/test/event-source'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
  localStorage.clear()
  document.documentElement.className = ''
})

const admin = { ...me, isAdmin: true }
const ready = () => json(200, { version: '0.1.0', needsSetup: false })

/** Signs `user` in to their personal library, whose pages these tests visit, all empty. */
function signedIn(user = me, handlers: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, user),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/timeline/buckets?scope=all': () => json(200, []),
    'GET /api/albums': () => json(200, []),
    'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
    ...handlers,
  })
}

const noProviders = () => json(200, [])

const heading = (name: string) => screen.findByRole('heading', { level: 1, name })

describe('app shell', () => {
  it.each([
    ['/', m.nav_photos, m.photos_empty_title],
    ['/albums', m.nav_albums, m.albums_empty_title],
    ['/favourites', m.nav_favourites, m.favourites_empty_title],
    ['/archive', m.nav_archive, m.archive_empty_title],
    ['/duplicates', m.nav_duplicates, m.duplicates_empty_title],
    ['/trash', m.nav_trash, m.trash_empty_title],
  ])('shows %s with its title and empty state', async (path, title, empty) => {
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/libraries': () => json(200, []),
      ...shellApi(),
      'GET /api/timeline/buckets?scope=all': () => json(200, []),
      'GET /api/duplicates?offset=0&limit=50': () => json(200, { groups: [], hasMore: false, trashDays: 30 }),
      'GET /api/timeline/buckets?scope=all&view=favourites': () => json(200, []),
      'GET /api/timeline/buckets?scope=all&view=archive': () => json(200, []),
      'GET /api/albums': () => json(200, []),
      'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
    })
    renderApp(path)

    // The photos name what is in view in the header themselves; there the title is for screen readers only.
    expect((await heading(title())).classList.contains('sr-only')).toBe(path === '/')
    expect(await screen.findByText(empty())).toBeTruthy()
    expect(document.title).toBe(`${title()} – ${PRODUCT_NAME}`)
  })

  it('listens for changes while signed in', async () => {
    signedIn()
    renderApp('/albums')
    await heading(m.nav_albums())

    expect(FakeEventSource.opened.map((source) => source.url)).toEqual(['/api/events'])
  })

  it('marks the current destination in the sidebar', async () => {
    signedIn()
    renderApp('/albums')
    await heading(m.nav_albums())

    const current = screen.getAllByRole('link').filter((link) => link.getAttribute('aria-current') === 'page')
    expect(current.map((link) => link.textContent)).toEqual([m.nav_albums()])
  })

  it('moves between destinations', async () => {
    signedIn()
    const { router, user } = renderApp('/')
    await heading(m.nav_photos())

    await user.click(screen.getByRole('link', { name: m.nav_trash() }))

    expect(await heading(m.nav_trash())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/trash')
  })

  it('shows the error page when the user cannot be loaded', async () => {
    mockApi({ 'GET /api/me': () => new Response('<html></html>', { status: 200 }) })
    renderApp('/')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
  })
})

describe('administration', () => {
  /** Answers what every administration page asks for, all empty. */
  const adminPages = {
    'GET /api/admin/users': () => json(200, []),
    'GET /api/admin/invitations': () => json(200, []),
    'GET /api/admin/oidc-providers': () => json(200, { redirectUri: null, providers: [] }),
    'GET /api/admin/settings': () => json(200, { snapshotsEnabled: true, trashDays: 30 }),
    'GET /api/admin/snapshots': () => json(200, []),
    'GET /api/admin/restore': () => json(200, idle),
    'GET /api/admin/integrity': () => json(200, { originals: 0, checked: 0, lastCheckedAt: null, problems: [] }),
    'GET /api/admin/jobs': () => json(200, []),
    'GET /api/admin/immich-sources': () => json(200, []),
    'GET /api/admin/import-folder': () => json(200, { configured: false, open: false }),
  }
  const adminLinks = () => [
    m.nav_users(),
    m.nav_sign_in(),
    m.nav_backups(),
    m.nav_trash(),
    m.nav_integrity(),
    m.nav_jobs(),
    m.nav_immich(),
  ]
  const openMenu = async (user: ReturnType<typeof renderApp>['user']) => {
    await user.click(screen.getByRole('button', { name: m.user_menu_label() }))
    return screen.findByRole('menu')
  }

  it('is not offered to others', async () => {
    signedIn()
    const { user } = renderApp('/')
    await heading(m.nav_photos())

    expect(screen.queryByRole('link', { name: m.nav_admin() })).toBeNull()
    const menu = await openMenu(user)
    expect(within(menu).queryByRole('menuitem', { name: m.nav_admin() })).toBeNull()
  })

  it('is offered to admins in the user menu', async () => {
    signedIn(admin, adminPages)
    const { router, user } = renderApp('/albums')
    await heading(m.nav_albums())

    const menu = await openMenu(user)
    await user.click(within(menu).getByRole('menuitem', { name: m.nav_admin() }))

    expect(await heading(m.nav_users())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/admin/users')
  })

  it('replaces the library sidebar with its own and leads back', async () => {
    signedIn(admin, adminPages)
    const { router, user } = renderApp('/')
    await heading(m.nav_photos())

    await user.click(screen.getByRole('link', { name: m.nav_admin() }))

    expect(await heading(m.nav_users())).toBeTruthy()
    expect(screen.queryByRole('link', { name: m.nav_albums() })).toBeNull()
    expect(screen.queryByRole('link', { name: m.nav_admin() })).toBeNull()
    for (const name of adminLinks()) expect(screen.getByRole('link', { name })).toBeTruthy()
    expect(screen.getByText(m.nav_admin_people())).toBeTruthy()
    expect(screen.getByText(m.nav_admin_data())).toBeTruthy()

    await user.click(screen.getByRole('link', { name: m.nav_back_to_library() }))

    expect(await heading(m.nav_photos())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/')
    expect(screen.getByRole('link', { name: m.nav_albums() })).toBeTruthy()
    expect(screen.queryByRole('link', { name: m.nav_sign_in() })).toBeNull()
  })

  it.each([
    ['/admin/users', m.nav_users],
    ['/admin/sign-in', m.nav_sign_in],
    ['/admin/backups', m.nav_backups],
    ['/admin/trash', m.nav_trash],
    ['/admin/integrity', m.nav_integrity],
    ['/admin/immich', m.nav_immich],
  ])('shows %s with its title and marks it in the sidebar', async (path, title) => {
    signedIn(admin, adminPages)
    renderApp(path)

    expect(await heading(title())).toBeTruthy()
    expect(document.title).toBe(`${title()} – ${PRODUCT_NAME}`)
    const current = screen.getAllByRole('link').filter((link) => link.getAttribute('aria-current') === 'page')
    expect(current.map((link) => link.textContent)).toEqual([title()])
  })

  it('opens its first page for /admin', async () => {
    signedIn(admin, adminPages)
    const { router } = renderApp('/admin')

    expect(await heading(m.nav_users())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/admin/users')
  })

  it('sends a bookmark of the former settings page to the backups', async () => {
    signedIn(admin, adminPages)
    const { router } = renderApp('/admin/settings')

    expect(await heading(m.nav_backups())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/admin/backups')
  })

  it.each([
    '/admin',
    '/admin/users',
    '/admin/sign-in',
    '/admin/backups',
    '/admin/trash',
    '/admin/integrity',
    '/admin/immich',
    '/admin/settings',
  ])('sends others away from %s', async (path) => {
    signedIn()
    const { router } = renderApp(path)

    expect(await heading(m.nav_photos())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/')
    expect(screen.queryByRole('link', { name: m.nav_back_to_library() })).toBeNull()
  })

  it('is left with Escape', async () => {
    signedIn(admin, adminPages)
    const { router, user } = renderApp('/admin/backups')
    await heading(m.nav_backups())

    await user.keyboard('{Escape}')

    expect(await heading(m.nav_photos())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/')
  })

  it('leaves Escape to a field', async () => {
    signedIn(admin, adminPages)
    const { router, user } = renderApp('/admin/trash')

    await user.click(await screen.findByLabelText(m.settings_trash_days_label()))
    await user.keyboard('{Escape}')

    expect(router.state.location.pathname).toBe('/admin/trash')
  })

  it.each([
    ['a menu', () => screen.getByRole('button', { name: m.user_menu_label() }), 'menu'],
    ['a dialog', () => screen.getByRole('button', { name: m.invitations_create() }), 'dialog'],
  ] as const)('leaves Escape to %s, which it closes', async (_, opener, role) => {
    signedIn(admin, adminPages)
    const { router, user } = renderApp('/admin/users')
    await heading(m.nav_users())

    await user.click(opener())
    await screen.findByRole(role)
    await user.keyboard('{Escape}')

    await waitFor(() => expect(screen.queryByRole(role)).toBeNull())
    expect(router.state.location.pathname).toBe('/admin/users')
  })
})

describe('user menu', () => {
  async function openMenu(user: ReturnType<typeof renderApp>['user']) {
    await user.click(await screen.findByRole('button', { name: m.user_menu_label() }))
    return screen.findByRole('menu')
  }

  it('shows who is signed in', async () => {
    signedIn()
    const { user } = renderApp('/')

    const menu = await openMenu(user)
    expect(within(menu).getByText(me.name)).toBeTruthy()
    expect(within(menu).getByText(me.username)).toBeTruthy()
  })

  it('switches the theme and keeps the choice', async () => {
    signedIn()
    const { user } = renderApp('/')

    const menu = await openMenu(user)
    await user.click(within(menu).getByRole('menuitemradio', { name: m.theme_dark() }))

    expect(document.documentElement.classList.contains('dark')).toBe(true)
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
  })

  it('signs out and forgets the user', async () => {
    let session = true
    const calls = signedIn(me, {
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
      'GET /api/me': () => (session ? json(200, me) : apiError(401, 'unauthenticated')),
      'DELETE /api/auth/session': () => {
        session = false
        return empty()
      },
    })
    copyColour({ exposure: 1 })
    const { router, user } = renderApp('/albums')

    const menu = await openMenu(user)
    await user.click(within(menu).getByRole('menuitem', { name: m.sign_out() }))

    expect(await screen.findByRole('heading', { name: m.sign_in_title() })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/sign-in')
    expect(router.options.context.queryClient.getQueryData(['me'])).toBeUndefined()
    expect(localStorage.getItem(COPIED_COLOUR_KEY)).toBeNull()
    expect(calls.some((call) => call.method === 'DELETE')).toBe(true)
  })

  it('stays signed in and says so when signing out fails', async () => {
    signedIn(me, {
      'DELETE /api/auth/session': () => Promise.reject(new TypeError('Failed to fetch')),
    })
    const { router, user } = renderApp('/')

    const menu = await openMenu(user)
    await user.click(within(menu).getByRole('menuitem', { name: m.sign_out() }))

    expect(await screen.findByText(m.error_network())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/')
  })

  it('goes to sign-in when the session is already gone', async () => {
    let sessionGone = false
    signedIn(me, {
      'GET /api/server': ready,
      'GET /api/auth/oidc/providers': noProviders,
      'GET /api/me': () => (sessionGone ? apiError(401, 'unauthenticated') : json(200, me)),
      'DELETE /api/auth/session': () => apiError(401, 'unauthenticated'),
    })
    const { router, user } = renderApp('/trash')

    const menu = await openMenu(user)
    sessionGone = true
    await user.click(within(menu).getByRole('menuitem', { name: m.sign_out() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/sign-in'))
    expect(router.state.location.search).toEqual({ redirect: '/trash' })
  })
})
