import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { PRODUCT_NAME } from '@/lib/product'
import { THEME_STORAGE_KEY } from '@/lib/theme'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'

afterEach(() => {
  vi.unstubAllGlobals()
  localStorage.clear()
  document.documentElement.className = ''
})

const admin = { ...me, isAdmin: true }
const ready = () => json(200, { version: '0.1.0', needsSetup: false })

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
      'GET /api/libraries/shared/invitations': () => json(200, []),
      'GET /api/timeline/buckets?scope=all': () => json(200, []),
      'GET /api/duplicates': () => json(200, { groups: [], hasMore: false, trashDays: 30 }),
      'GET /api/timeline/buckets?scope=all&view=favourites': () => json(200, []),
      'GET /api/timeline/buckets?scope=all&view=archive': () => json(200, []),
      'GET /api/albums': () => json(200, []),
      'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
    })
    renderApp(path)

    expect(await heading(title())).toBeTruthy()
    expect(await screen.findByText(empty())).toBeTruthy()
    expect(document.title).toBe(`${title()} – ${PRODUCT_NAME}`)
  })

  it('listens for changes while signed in', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    renderApp('/albums')
    await heading(m.nav_albums())

    expect(FakeEventSource.opened.map((source) => source.url)).toEqual(['/api/events'])
  })

  it('marks the current destination in the sidebar', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    renderApp('/albums')
    await heading(m.nav_albums())

    const current = screen.getAllByRole('link').filter((link) => link.getAttribute('aria-current') === 'page')
    expect(current.map((link) => link.textContent)).toEqual([m.nav_albums()])
  })

  it('moves between destinations', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    const { router, user } = renderApp('/')
    await heading(m.nav_photos())

    await user.click(screen.getByRole('link', { name: m.nav_trash() }))

    expect(await heading(m.nav_trash())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/trash')
  })

  it('shows administration only to admins', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    renderApp('/')
    await heading(m.nav_photos())

    expect(screen.queryByText(m.nav_admin())).toBeNull()
    expect(screen.queryByRole('link', { name: m.nav_users() })).toBeNull()
  })

  it('offers administration to admins', async () => {
    mockApi({ 'GET /api/me': () => json(200, admin) })
    renderApp('/')
    await heading(m.nav_photos())

    expect(screen.getByRole('link', { name: m.nav_users() })).toBeTruthy()
    expect(screen.getByRole('link', { name: m.nav_settings() })).toBeTruthy()
  })

  it('sends others away from administration', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    const { router } = renderApp('/admin/settings')

    expect(await heading(m.nav_photos())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/')
  })

  it('opens the first administration page for /admin', async () => {
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/admin/users': () => json(200, []),
    })
    const { router } = renderApp('/admin')

    expect(await heading(m.nav_users())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/admin/users')
  })

  it('shows the error page when the user cannot be loaded', async () => {
    mockApi({ 'GET /api/me': () => new Response('<html></html>', { status: 200 }) })
    renderApp('/')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
  })
})

describe('user menu', () => {
  async function openMenu(user: ReturnType<typeof renderApp>['user']) {
    await user.click(await screen.findByRole('button', { name: m.user_menu_label() }))
    return screen.findByRole('menu')
  }

  it('shows who is signed in', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    const { user } = renderApp('/')

    const menu = await openMenu(user)
    expect(within(menu).getByText(me.name)).toBeTruthy()
    expect(within(menu).getByText(me.username)).toBeTruthy()
  })

  it('switches the theme and keeps the choice', async () => {
    mockApi({ 'GET /api/me': () => json(200, me) })
    const { user } = renderApp('/')

    const menu = await openMenu(user)
    await user.click(within(menu).getByRole('menuitemradio', { name: m.theme_dark() }))

    expect(document.documentElement.classList.contains('dark')).toBe(true)
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
  })

  it('signs out and forgets the user', async () => {
    let signedIn = true
    const calls = mockApi({
      'GET /api/server': ready,
      'GET /api/me': () => (signedIn ? json(200, me) : apiError(401, 'unauthenticated')),
      'DELETE /api/auth/session': () => {
        signedIn = false
        return empty()
      },
    })
    const { router, user } = renderApp('/albums')

    const menu = await openMenu(user)
    await user.click(within(menu).getByRole('menuitem', { name: m.sign_out() }))

    expect(await screen.findByRole('heading', { name: m.sign_in_title() })).toBeTruthy()
    expect(router.state.location.pathname).toBe('/sign-in')
    expect(router.options.context.queryClient.getQueryData(['me'])).toBeUndefined()
    expect(calls.some((call) => call.method === 'DELETE')).toBe(true)
  })

  it('stays signed in and says so when signing out fails', async () => {
    mockApi({
      'GET /api/me': () => json(200, me),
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
    mockApi({
      'GET /api/server': ready,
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
