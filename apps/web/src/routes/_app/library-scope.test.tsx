import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { timelineAssetLink } from '@/components/timeline/tile-link'
import type { Library } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { empty, json, mockApi } from '@/test/api'
import { chooseLibrary, libraryFilter, me, renderApp, shellApi } from '@/test/app'
import { personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void
beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})
afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const nobody = { enabled: true, people: [], suggestionCount: 0 }

/** A library without photos, whose answers do not depend on the scope; the calls tell which was asked for. */
function libraryApi(libraries: () => Library[] = () => [personal, shared]) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    ...shellApi(),
    'GET /api/libraries': () => json(200, libraries()),
    'GET /api/timeline/buckets': () => json(200, []),
    'GET /api/places': () => json(200, []),
    'GET /api/people': () => json(200, nobody),
    'GET /api/people/suggestions': () => json(200, { people: [], alike: [], faces: [] }),
  })
}

const nav = (name: string) => screen.findByRole('link', { name })
describe('the libraries shown', () => {
  it('stay chosen from page to page, until both are chosen again', async () => {
    const calls = libraryApi()
    const { router, user } = renderApp('/')
    await chooseLibrary(user, m.library_both(), m.library_shared())
    await waitFor(() => expect(router.state.location.href).toBe('/?scope=shared'))

    await user.click(await nav(m.nav_people()))
    expect(await screen.findByText(m.people_empty_title())).toBeTruthy()
    expect(router.state.location.href).toBe('/people?scope=shared')
    expect(calls.map(({ path }) => path)).toContain('/api/people?scope=shared')
    // A page without the choice in between does not lose it.
    await user.click(await nav(m.nav_albums()))
    await waitFor(() => expect(router.state.location.href).toBe('/albums'))
    await waitFor(() => expect(libraryFilter(m.library_shared())).toBeNull())

    await user.click(await nav(m.nav_places()))
    expect(await screen.findByText(m.places_empty_title())).toBeTruthy()
    expect(router.state.location.href).toBe('/places?scope=shared')
    await chooseLibrary(user, m.library_shared(), m.library_both())
    await waitFor(() => expect(router.state.location.href).toBe('/places'))
    expect(libraryFilter(m.library_both())).toBeNull()

    await user.click(await nav(m.nav_photos()))
    await waitFor(() => expect(router.state.location.href).toBe('/'))
    expect(await screen.findByText(m.photos_empty_title())).toBeTruthy()
  })

  it.each(['/places', '/people', '/people/review', '/favourites', '/archive'])(
    'are named on %s only while one is left out',
    async (page) => {
      libraryApi()
      renderApp(page)
      await waitFor(() => expect(document.querySelector('[data-slot=empty]')).toBeTruthy())
      expect(screen.queryByRole('button', { name: m.library_filter({ shown: m.library_both() }) })).toBeNull()
      cleanup()

      renderApp(`${page}?scope=personal`)
      expect(
        await screen.findByRole('button', { name: m.library_filter({ shown: m.library_personal() }) }),
      ).toBeTruthy()
    },
  )

  it('come from the address, also on the way back, and are both again after a new start', async () => {
    libraryApi()
    const { router, user } = renderApp('/places?scope=personal')
    await waitFor(() => expect(libraryFilter(m.library_personal())).toBeTruthy())
    expect((await nav(m.nav_photos())).getAttribute('href')).toBe('/?scope=personal')

    await chooseLibrary(user, m.library_personal(), m.library_shared())
    await waitFor(() => expect(router.state.location.href).toBe('/places?scope=shared'))
    act(() => router.history.back())
    await waitFor(() => expect(router.state.location.href).toBe('/places?scope=personal'))
    await waitFor(async () => expect((await nav(m.nav_photos())).getAttribute('href')).toBe('/?scope=personal'))
    cleanup()

    const again = renderApp('/places')
    expect((await nav(m.nav_photos())).getAttribute('href')).toBe('/')
    expect(again.router.state.location.href).toBe('/places')
  })

  it('are both where the address names none that exists', async () => {
    const calls = libraryApi()
    const { router } = renderApp('/people?scope=everything')
    expect(await screen.findByText(m.people_empty_title())).toBeTruthy()

    expect(calls.map(({ path }) => path)).toContain('/api/people?scope=all')
    expect(router.state.location.href).toBe('/people')
  })

  it('are both for a link that says so, whatever is chosen', async () => {
    libraryApi()
    const { router } = renderApp('/?scope=shared')
    await waitFor(() => expect(libraryFilter(m.library_shared())).toBeTruthy())

    const { href } = router.buildLocation(timelineAssetLink({ view: 'library', scope: 'all' }, 'a'))
    expect(href).toBe('/photos/a')
  })

  it('mark the page one is on in the sidebar, whose links carry them', async () => {
    libraryApi()
    renderApp('/places?scope=shared')
    await waitFor(() => expect(libraryFilter(m.library_shared())).toBeTruthy())

    expect((await nav(m.nav_places())).hasAttribute('data-active')).toBe(true)
    expect((await nav(m.nav_people())).hasAttribute('data-active')).toBe(false)
  })

  it('are both without a shared library, and offer nothing', async () => {
    const calls = libraryApi(() => [personal])
    const { router } = renderApp('/places?scope=shared')

    await waitFor(() => expect(router.state.location.href).toBe('/places'))
    await waitFor(() => expect(calls.map(({ path }) => path)).toContain('/api/places?scope=all'))
    expect(libraryFilter(m.library_shared())).toBeNull()
    expect((await nav(m.nav_photos())).getAttribute('href')).toBe('/')
    await act(() => router.navigate({ to: '/' }))
    expect(await screen.findByText(m.photos_empty_title())).toBeTruthy()
    expect(libraryFilter(m.library_both())).toBeNull()
  })

  it.each(['/people?scope=shared', '/albums'])('are both again once the shared one is left on %s', async (page) => {
    let libraries = [personal, shared]
    libraryApi(() => libraries)
    const { router, user } = renderApp('/?scope=shared')
    await waitFor(() => expect(libraryFilter(m.library_shared())).toBeTruthy())
    await act(() => router.navigate({ href: page }))

    libraries = [personal]
    await act(() => router.options.context.queryClient.invalidateQueries())
    await waitFor(() => expect(router.state.location.search).toEqual({}))
    await user.click(await nav(m.nav_photos()))
    await waitFor(() => expect(router.state.location.href).toBe('/'))
    expect(await screen.findByText(m.photos_empty_title())).toBeTruthy()
  })

  it('are both for the next user', async () => {
    libraryApi()
    const { router, user } = renderApp('/?scope=shared')
    await waitFor(() => expect(libraryFilter(m.library_shared())).toBeTruthy())
    mockApi({
      'DELETE /api/auth/session': () => empty(),
      'GET /api/server': () => json(200, { needsSetup: false }),
      'GET /api/auth/oidc/providers': () => json(200, []),
      'GET /api/me': () => json(401, { error: 'unauthenticated', message: '' }),
    })
    await user.click(screen.getByRole('button', { name: m.user_menu_label() }))
    await user.click(within(await screen.findByRole('menu')).getByRole('menuitem', { name: m.sign_out() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/sign-in'))
    await waitFor(() => expect(router.buildLocation({ to: '/places' }).href).toBe('/places'))
  })
})
