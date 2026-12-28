import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { HiddenAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withWindowLayout } from '@/test/layout'
import { lockInAnotherTab } from '@/test/other-tab'
import { ben, entry, personal, shared, withLayoutWidth } from '@/test/timeline'
import { withMotionTokens } from '@/test/tokens'

let restore: (() => void)[]

beforeEach(() => {
  restore = [withLayoutWidth(1000), withMotionTokens()]
  withWindowLayout()
})

afterEach(() => {
  for (const undo of restore) undo()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const TRASHED = { daysLeft: 30, expiresAt: '2026-12-31T00:00:00Z', trashedBy: { id: me.id, name: me.name } }

const hidden = (id: string, extra: Parameters<typeof entry>[3] = {}, daysLeft?: number): HiddenAsset => ({
  asset: entry(id, '2024-05', 1, extra),
  createdAt: '2024-06-01T00:00:00Z',
  trash: daysLeft === undefined ? null : { ...TRASHED, daysLeft },
})

const named = (body: unknown) => (body as { assetIds: string[] }).assetIds

/** A server with a hidden area that opens with the password. */
function areaApi(assets: HiddenAsset[], { open = false }: { open?: boolean } = {}) {
  const area = { open, assets }
  const inside = (answer: (call: ApiCall) => Response) => (call: ApiCall) =>
    area.open ? answer(call) : apiError(403, 'confirmation_required')
  const change = (next: (entry: HiddenAsset) => HiddenAsset[]) =>
    inside(({ body }) => {
      area.assets = area.assets.flatMap((entry) => (named(body).includes(entry.asset.id) ? next(entry) : [entry]))
      return empty()
    })
  const calls = mockApi({
    ...shellApi(),
    'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
    'GET /api/auth/oidc/providers': () => json(200, []),
    'GET /api/timeline/buckets?scope=all': () => json(200, []),
    'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
    'POST /api/me/confirmation': ({ body }) => {
      if ((body as { password: string }).password !== 'correct horse') return apiError(403, 'wrong_password')
      area.open = true
      return empty()
    },
    'GET /api/hidden/assets': inside(() => json(200, { assets: area.assets, hasMore: false })),
    'DELETE /api/hidden/open': () => {
      area.open = false
      return empty()
    },
    'POST /api/hidden/assets/unhide': change(() => []),
    'POST /api/hidden/assets/delete': change(() => []),
    'POST /api/hidden/assets/trash': change(({ asset, createdAt }) => [{ asset, createdAt, trash: TRASHED }]),
    'POST /api/hidden/assets/restore': change(({ asset, createdAt }) => [{ asset, createdAt, trash: null }]),
  })
  return { calls, area }
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
const shownTile = (id: string) => waitFor(() => tile(id) ?? Promise.reject(new Error(id)))
const lockedPage = () => screen.findByText(m.hidden_locked_title())
const bodies = (calls: ApiCall[], path: string) => calls.filter((call) => call.path === path).map((call) => call.body)
type User = ReturnType<typeof renderApp>['user']
const pick = async (user: User, id: string) =>
  user.click(
    within((await shownTile(id)).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }),
  )
const action = async (name: string) =>
  within(await screen.findByRole('toolbar', { name: m.selection_label() })).getByRole('button', { name })

describe('what the user hides', () => {
  it('shows after a confirmation of its own, with pictures from the area alone', async () => {
    const { calls } = areaApi([hidden('a'), hidden('b')])
    const { user } = renderApp('/hidden')

    await lockedPage()
    await user.click(screen.getByRole('button', { name: m.hidden_unlock() }))
    const dialog = await screen.findByRole('dialog', { name: m.confirm_title() })
    await user.type(within(dialog).getByLabelText(m.field_password()), 'wrong')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))
    expect(await within(dialog).findByText(m.error_wrong_password())).toBeTruthy()
    expect(tile('a')).toBeNull()
    await user.clear(within(dialog).getByLabelText(m.field_password()))
    await user.type(within(dialog).getByLabelText(m.field_password()), 'correct horse')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))

    const picture = within(await shownTile('a')).getByRole('presentation', { hidden: true })
    expect(picture.getAttribute('src')).toBe('/api/hidden/assets/a/thumbnail')
    expect(bodies(calls, '/api/me/confirmation').at(-1)).toEqual({ password: 'correct horse', purpose: 'hidden' })
    expect(screen.queryByText(m.hidden_locked_title())).toBeNull()
  })

  it('gets no stars, in the grid and in the viewer, and says why', async () => {
    areaApi([hidden('a')], { open: true })
    const { user } = renderApp('/hidden')
    await pick(user, 'a')
    await user.keyboard('3')
    expect(await screen.findByText(m.stars_hidden())).toBeTruthy()
    await user.keyboard('{Escape}')
    const focused = await shownTile('a')
    focused.focus()
    await user.keyboard('0')
    await waitFor(() => expect(screen.getAllByText(m.stars_hidden())).toHaveLength(2))
    await user.keyboard('{Enter}')
    await screen.findByRole('dialog')
    await user.keyboard('5')
    await waitFor(() => expect(screen.getAllByText(m.stars_hidden())).toHaveLength(3))
  })

  it('is no different while it is closed, whether anything is hidden or not', async () => {
    areaApi([])
    renderApp('/hidden')
    await lockedPage()
    const empty = document.body.textContent
    document.body.replaceChildren()

    areaApi([hidden('a')])
    renderApp('/hidden')
    await lockedPage()
    expect(document.body.textContent).toBe(empty)
  })

  it('locks by the button, and shows nothing until it is confirmed again', async () => {
    const { area, calls } = areaApi([hidden('a')], { open: true })
    const { user } = renderApp('/hidden')
    await shownTile('a')

    await user.click(screen.getByRole('button', { name: m.hidden_lock() }))

    await lockedPage()
    expect(tile('a')).toBeNull()
    expect(area.open).toBe(false)
    const asked = calls.length
    fireEvent(document, new Event('visibilitychange'))
    expect(calls).toHaveLength(asked)
  })

  it('locks when the page is left, also for who comes right back', async () => {
    const { area } = areaApi([hidden('a')], { open: true })
    const { router, user } = renderApp('/hidden')
    await shownTile('a')

    await user.click(screen.getByRole('link', { name: m.nav_trash() }))
    await screen.findByText(m.trash_empty_title())
    expect(area.open).toBe(false)

    router.history.back()
    await lockedPage()
    expect(tile('a')).toBeNull()
  })

  it('locks with another tab, without closing the area once more', async () => {
    const { calls } = areaApi([hidden('a')], { open: true })
    const { router } = renderApp('/hidden')
    await shownTile('a')
    await router.navigate({ to: '/hidden', state: { hiddenAsset: 'a' } })
    await screen.findByRole('dialog')

    lockInAnotherTab()

    await lockedPage()
    expect(tile('a')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(calls.filter(({ method }) => method === 'DELETE')).toEqual([])
  })

  it('locks once the server has closed the area', async () => {
    const { area } = areaApi([hidden('a')], { open: true })
    const { user } = renderApp('/hidden')
    await pick(user, 'a')
    area.open = false

    await user.click(await action(m.action_unhide()))

    await lockedPage()
    expect(tile('a')).toBeNull()
    expect(area.assets).toHaveLength(1)
  })

  it('says what a provider refused, until it is unlocked', async () => {
    areaApi([hidden('a')])
    const { router, user } = renderApp('/hidden?oidcError=oidc_wrong_identity')

    expect(await screen.findByRole('alert')).toBeTruthy()
    await waitFor(() => expect(router.state.location.search).toEqual({}))
    await user.click(screen.getByRole('button', { name: m.hidden_unlock() }))
    await user.type(await screen.findByLabelText(m.field_password()), 'correct horse')
    await user.click(screen.getByRole('button', { name: m.confirm_submit() }))
    await user.click(await screen.findByRole('button', { name: m.hidden_lock() }))
    await lockedPage()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('tells how to hide something when there is nothing', async () => {
    areaApi([], { open: true })
    renderApp('/hidden')

    expect(await screen.findByText(m.hidden_empty_title())).toBeTruthy()
  })

  it('shows picked photos again', async () => {
    const { area, calls } = areaApi([hidden('a'), hidden('b'), hidden('c')], { open: true })
    const { user } = renderApp('/hidden')

    await pick(user, 'a')
    await user.click(await shownTile('b'))
    await user.click(await action(m.action_unhide()))

    expect(await screen.findByText(m.unhide_done({ count: 2, shown: '2' }))).toBeTruthy()
    expect(bodies(calls, '/api/hidden/assets/unhide')).toEqual([{ assetIds: ['a', 'b'] }])
    await waitFor(() => expect(tile('a')).toBeNull())
    expect(area.assets.map(({ asset }) => asset.id)).toEqual(['c'])
  })

  it('takes photos to the trash and back, and deletes them for good only after asking', async () => {
    const { area } = areaApi([hidden('a')], { open: true })
    const { user } = renderApp('/hidden')

    await pick(user, 'a')
    await user.click(await action(m.action_trash()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))
    await waitFor(() => expect(tile('a')?.getAttribute('aria-label')).toContain(m.hidden_in_trash()))
    await user.click(await action(m.trash_restore()))
    await waitFor(() => expect(tile('a')?.getAttribute('aria-label')).not.toContain(m.hidden_in_trash()))
    await user.click(await action(m.action_trash()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))
    await user.click(await waitFor(() => action(m.trash_delete())))
    const dialog = await screen.findByRole('alertdialog', { name: m.trash_delete_title({ count: 1, shown: '1' }) })
    expect(area.assets).toHaveLength(1)
    await user.click(within(dialog).getByRole('button', { name: m.trash_delete() }))

    expect(await screen.findByText(m.hidden_empty_title())).toBeTruthy()
  })

  it('leaves to the others for good what they added to the shared library', async () => {
    areaApi([hidden('a', { libraryId: shared.id, contributorId: ben.id }, 3)], { open: true })
    const { user } = renderApp('/hidden')

    await pick(user, 'a')
    const blocked = await action(m.trash_delete())
    expect(blocked.getAttribute('aria-description')).toBe(m.trash_delete_forbidden())
  })

  it('opens in the viewer without its address naming the photo, and goes on once one is shown again', async () => {
    const { calls } = areaApi([hidden('a'), hidden('b', {}, 2)], { open: true })
    const { router, user } = renderApp('/hidden')

    await user.click(await shownTile('a'))
    let viewer = await screen.findByRole('dialog')
    expect(router.state.location.href).toBe('/hidden')
    expect([...viewer.querySelectorAll('img')].map((image) => image.getAttribute('src'))).toContain(
      '/api/hidden/assets/a/preview',
    )
    expect(within(viewer).getByRole('link', { name: m.viewer_download() }).getAttribute('href')).toBe(
      '/api/hidden/assets/a/original',
    )
    await user.click(within(viewer).getByRole('button', { name: m.action_unhide() }))

    viewer = await screen.findByRole('dialog')
    expect(await within(viewer).findByText(new RegExp(m.hidden_in_trash()))).toBeTruthy()
    expect(bodies(calls, '/api/hidden/assets/unhide')).toEqual([{ assetIds: ['a'] }])
    await user.click(within(viewer).getByRole('button', { name: m.action_unhide() }))
    expect(await screen.findByText(m.hidden_empty_title())).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('has no photo in the viewer that is not there any more', async () => {
    areaApi([hidden('a')], { open: true })
    const { router } = renderApp('/hidden')
    await shownTile('a')

    await router.navigate({ to: '/hidden', state: { hiddenAsset: 'gone' } })

    await waitFor(() => expect(router.state.location.state.hiddenAsset).toBeUndefined())
    expect(screen.queryByRole('dialog')).toBeNull()
  })
})
